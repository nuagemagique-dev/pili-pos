PRAGMA foreign_keys=OFF;
BEGIN TRANSACTION;
CREATE TABLE _migrations_applied (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            applied_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
INSERT INTO "_migrations_applied" VALUES(1,'initial-schema','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(2,'catalogue-fiscal-fields','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(3,'booking-periods','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(4,'fiscal-archive-append-only','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(5,'ticket-deliveries','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(6,'original-prints','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(7,'german-language','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(8,'meal-voucher-payments','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(9,'shifts-and-pre-bill','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(10,'pending-signs','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(11,'table-plan','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(20,'hubrise-transport','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(21,'catalog-sync','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(22,'webshop-orders','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(23,'price-changes','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(24,'platform-charges','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(25,'integration-switch','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(26,'product-codes','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(27,'eft-payments','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(28,'presence-registration','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(30,'till-discounts','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(31,'kitchen-notes','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(40,'invoicing','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(41,'sold-out','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(42,'menu-editor','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(60,'owner-settings-alerts','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(61,'allergens','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(62,'courses','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(63,'gift-vouchers','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(70,'staff-badges','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(80,'sale-by-weight','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(81,'bowl-options','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(90,'takeaway-tags','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(91,'table-zones-covers','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(92,'favourites-cache','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(93,'till-discount-pin-reuse','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(94,'pili-api','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(95,'catalog-changes','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(96,'catalog-pull','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(97,'catalog-error-codes','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(98,'catalog-export-id','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(99,'catalog-sent-exports','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(100,'catalog-holds-publish','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(101,'hot-path-indexes','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(102,'price-change-line-index','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(103,'archive-lookups-raw-answer','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(104,'integrity-triggers','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(105,'pending-sign-closures','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(106,'late-sign-answers','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(107,'eft-manual-resolutions','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(108,'takeaway-pay-on-collection','2026-12-26 02:14:34');
INSERT INTO "_migrations_applied" VALUES(109,'bill-splits','2026-12-26 02:14:34');
CREATE TABLE allergen_change_log (
    id INTEGER PRIMARY KEY,
    entity_type TEXT NOT NULL CHECK(entity_type IN ('menu_item','modifier')),
    entity_id INTEGER NOT NULL,
    before_json TEXT NOT NULL,
    after_json TEXT NOT NULL,
    source TEXT NOT NULL CHECK(source IN ('catalog','local')),
    changed_by TEXT,
    changed_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE allergen_declarations (
    entity_type TEXT NOT NULL CHECK(entity_type IN ('menu_item','modifier')),
    entity_id INTEGER NOT NULL,
    source TEXT NOT NULL CHECK(source IN ('catalog','local')),
    declared_at TEXT NOT NULL DEFAULT (datetime('now')),
    -- INSZ of the manager for a local edit; NULL for a catalog sync.
    declared_by TEXT,
    PRIMARY KEY (entity_type, entity_id)
);
CREATE TABLE b2b_customers (
    id INTEGER PRIMARY KEY,
    vat_number TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    street TEXT NOT NULL,
    postal_code TEXT NOT NULL,
    city TEXT NOT NULL,
    country_code TEXT NOT NULL DEFAULT 'BE',
    peppol_status TEXT NOT NULL DEFAULT 'unknown'
        CHECK(peppol_status IN ('unknown','registered','not_registered')),
    peppol_checked_at TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_by TEXT
);
CREATE TABLE badge_log (
    id INTEGER PRIMARY KEY,
    action TEXT NOT NULL CHECK (action IN ('link', 'revoke', 'settings')),
    badge_id INTEGER REFERENCES staff_badges(id),
    user_insz TEXT,
    -- revoke: the reason; settings: JSON of the new values.
    detail TEXT,
    -- Manager INSZ; NULL for the engine (key_changed).
    changed_by TEXT,
    changed_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE badge_scans (
    id INTEGER PRIMARY KEY,
    outcome TEXT NOT NULL CHECK (outcome IN
        ('clock_in', 'clock_out', 'presence_failed', 'login', 'pin_required', 'unknown', 'revoked', 'refused')),
    user_insz TEXT,
    -- First 12 hex chars of the badge hash, never the badge number.
    badge_ref TEXT NOT NULL,
    -- The refusal code or the FDM error.
    detail TEXT,
    scanned_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE badge_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    reader TEXT NOT NULL DEFAULT 'off' CHECK (reader IN ('off', 'nfc', 'usb')),
    login_enabled INTEGER NOT NULL DEFAULT 0 CHECK (login_enabled IN (0, 1)),
    wedge_max_gap_ms INTEGER NOT NULL DEFAULT 50 CHECK (wedge_max_gap_ms BETWEEN 10 AND 200),
    wedge_min_len INTEGER NOT NULL DEFAULT 6 CHECK (wedge_min_len BETWEEN 4 AND 32),
    wedge_max_len INTEGER NOT NULL DEFAULT 32 CHECK (wedge_max_len BETWEEN 4 AND 64),
    -- First 16 hex chars of HMAC(badge key, "pili-badge-check/1"); NULL until a key exists.
    key_check TEXT,
    changed_at TEXT NOT NULL DEFAULT (datetime('now')),
    changed_by TEXT,
    CHECK (wedge_min_len <= wedge_max_len)
);
INSERT INTO "badge_settings" VALUES(1,'off',0,50,6,32,NULL,'2026-12-26 02:14:34',NULL);
CREATE TABLE bill_split_entries (
    id INTEGER PRIMARY KEY,
    child_order_id INTEGER NOT NULL REFERENCES bill_splits(child_order_id),
    parent_entry_id INTEGER NOT NULL REFERENCES order_entries(id),
    quantity INTEGER NOT NULL CHECK (quantity > 0)
);
CREATE TABLE bill_split_lines (
    child_line_id INTEGER PRIMARY KEY,
    child_order_id INTEGER NOT NULL REFERENCES bill_splits(child_order_id),
    parent_line_id INTEGER NOT NULL,
    quantity INTEGER NOT NULL CHECK (quantity > 0)
);
CREATE TABLE bill_splits (
    child_order_id INTEGER PRIMARY KEY REFERENCES orders(id),
    parent_order_id INTEGER NOT NULL REFERENCES orders(id),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    settled_at TEXT,
    CHECK (child_order_id <> parent_order_id)
);
CREATE TABLE booking_periods (
    id TEXT PRIMARY KEY,
    booking_date TEXT NOT NULL,
    opened_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    closed_at TEXT,
    closing_event_id INTEGER REFERENCES fiscal_events(id),
    CHECK ((closed_at IS NULL) = (closing_event_id IS NULL))
);
INSERT INTO "booking_periods" VALUES('eb35cd42-9ee7-40d2-a86c-c480170fa579','2026-12-25','2026-12-26T02:14:34.741Z','2026-12-26T02:14:34.749Z',2);
INSERT INTO "booking_periods" VALUES('610ef7ee-0409-43bb-a083-ad190c84f4fc','2026-12-25','2026-12-26T02:14:34.791Z',NULL,NULL);
CREATE TABLE bowl_option_lines (
    line_id INTEGER PRIMARY KEY,
    bowl_line_id INTEGER NOT NULL,
    order_id INTEGER NOT NULL REFERENCES orders(id),
    CHECK (line_id <> bowl_line_id)
);
CREATE TABLE catalog_change_state (
    change_id TEXT PRIMARY KEY REFERENCES catalog_changes(change_id),
    state TEXT NOT NULL DEFAULT 'pending'
        CHECK(state IN ('pending','applied','superseded','invalid','baseline','carried')),
    remote_version INTEGER,
    message TEXT,
    attempts INTEGER NOT NULL DEFAULT 0,
    last_attempt_at TEXT,
    settled_at TEXT
, retry_at TEXT, held_reason TEXT, held_entity TEXT, held_key TEXT);
CREATE TABLE catalog_changes (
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
CREATE TABLE catalog_field_clock (
    entity TEXT NOT NULL,
    key TEXT NOT NULL,
    field TEXT NOT NULL,
    changed_at TEXT NOT NULL,
    change_id TEXT NOT NULL,
    origin TEXT NOT NULL CHECK(origin IN ('pos','dashboard')),
    PRIMARY KEY (entity, key, field)
);
CREATE TABLE catalog_known_keys (
    entity TEXT NOT NULL CHECK(entity IN ('category','item','group','option')),
    key TEXT NOT NULL,
    known_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (entity, key)
);
CREATE TABLE catalog_pending_keys (
    entity TEXT NOT NULL CHECK(entity IN ('category','item','group','option')),
    key TEXT NOT NULL,
    reason TEXT NOT NULL DEFAULT 'manual_link',
    message TEXT,
    listed_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (entity, key)
);
CREATE TABLE catalog_publish_requests (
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
CREATE TABLE catalog_sent_exports (
    id INTEGER PRIMARY KEY,
    export_id TEXT UNIQUE,
    sha256 TEXT,
    catalog TEXT NOT NULL,
    mark INTEGER NOT NULL,
    sent_at TEXT NOT NULL
);
CREATE TABLE catalog_sync_cursor (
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
, last_pull_at TEXT, pull_error TEXT, last_error_code TEXT, pull_error_code TEXT, sent_export_id TEXT, sent_sha256 TEXT, reset_epoch INTEGER NOT NULL DEFAULT 0, pending_keys_at TEXT, restoring INTEGER NOT NULL DEFAULT 0);
INSERT INTO "catalog_sync_cursor" VALUES(1,NULL,'none',NULL,0,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,0,NULL,0);
CREATE TABLE catalog_sync_state (
    source TEXT PRIMARY KEY,
    manages_menu INTEGER NOT NULL DEFAULT 0,
    hash TEXT,
    applied_at TEXT,
    rejected_at TEXT,
    issues_json TEXT,
    catalog_json TEXT
);
CREATE TABLE categories (
    id INTEGER PRIMARY KEY,
    external_id TEXT UNIQUE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    color TEXT,
    active INTEGER NOT NULL DEFAULT 1
, hidden INTEGER NOT NULL DEFAULT 0);
INSERT INTO "categories" VALUES(1,NULL,0,NULL,1,0);
INSERT INTO "categories" VALUES(990000,'pili:system',9999,NULL,0,0);
CREATE TABLE eft_manual_resolutions (
    id INTEGER PRIMARY KEY,
    payment_id INTEGER NOT NULL UNIQUE REFERENCES eft_payments(id),
    outcome TEXT NOT NULL CHECK(outcome IN ('approved','declined')),
    -- The terminal's reference of the charge, required when approved.
    terminal_reference TEXT,
    -- What the terminal's journal shows of the card, when approved: its
    -- kind (required) and its brand (optional, normalised). They decide
    -- the signed payment type (a meal-voucher brand is CHEQUE_MEAL).
    card_type TEXT CHECK(card_type IN ('debit','credit','unknown')),
    brand TEXT,
    -- Why the manager settled it by hand (free text, required).
    reason TEXT NOT NULL CHECK(length(trim(reason)) > 0),
    -- What the payment said before (its last unknown detail).
    previous_detail TEXT,
    manager_insz TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    CHECK(outcome <> 'approved'
        OR (terminal_reference IS NOT NULL AND length(trim(terminal_reference)) > 0)),
    CHECK(outcome <> 'approved' OR card_type IS NOT NULL),
    CHECK(outcome = 'approved' OR (card_type IS NULL AND brand IS NULL))
);
CREATE TABLE eft_payments (
    id INTEGER PRIMARY KEY,
    -- UUID v4 sent to the terminal (idempotency key, status key).
    reference TEXT NOT NULL UNIQUE,
    order_id INTEGER NOT NULL REFERENCES orders(id),
    -- pos.json payment_terminal.kind
    terminal_kind TEXT NOT NULL,
    amount_cents INTEGER NOT NULL CHECK(amount_cents > 0),
    status TEXT NOT NULL DEFAULT 'sent'
        CHECK(status IN ('sent','approved','declined','cancelled','unknown','not_sent')),
    card_type TEXT CHECK(card_type IN ('debit','credit','unknown')),
    brand TEXT,
    terminal_reference TEXT,
    authorisation_code TEXT,
    masked_pan TEXT,
    customer_receipt TEXT,
    -- Why it was declined, what is missing for 'unknown', the error
    -- for 'not_sent'.
    detail TEXT,
    user_insz TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    resolved_at TEXT,
    -- The sale (fiscal event N) this payment was settled in.
    used_event_id INTEGER REFERENCES fiscal_events(id),
    -- An approved payment always says which card type to sign.
    CHECK(status <> 'approved' OR card_type IS NOT NULL)
);
CREATE TABLE favourites_cache_meta (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    computed_at TEXT NOT NULL,
    last_z_id INTEGER NOT NULL
);
CREATE TABLE favourites_top_sold (
    rank INTEGER PRIMARY KEY,
    menu_item_id INTEGER NOT NULL,
    units INTEGER NOT NULL
);
CREATE TABLE fiscal_counters (
    event_label TEXT PRIMARY KEY,
    current_value INTEGER NOT NULL DEFAULT 0
);
INSERT INTO "fiscal_counters" VALUES('N',4);
INSERT INTO "fiscal_counters" VALUES('R',2);
INSERT INTO "fiscal_counters" VALUES('P',1);
CREATE TABLE fiscal_events (
    id INTEGER PRIMARY KEY,
    event_type TEXT NOT NULL CHECK(event_type IN ('N','P','T','C','I','F','S','R')),
    sequence_number INTEGER NOT NULL,
    order_id INTEGER REFERENCES orders(id),
    pos_id TEXT NOT NULL,
    terminal_id TEXT NOT NULL,
    user_insz TEXT NOT NULL,
    event_data_json TEXT NOT NULL,
    fdm_response_json TEXT,
    fdm_id TEXT,
    fdm_datetime TEXT,
    event_label TEXT,
    short_signature TEXT,
    qr_data TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    archived INTEGER NOT NULL DEFAULT 0, fdm_raw_response TEXT,
    UNIQUE(event_type, sequence_number)
);
INSERT INTO "fiscal_events" VALUES(1,'N',1,1,'CFOD0061234567','POS1','12345678958','{"language":"FR","vatNo":"BE0499999960","estNo":"2123456791","posId":"CFOD0061234567","posFiscalTicketNo":1,"posDateTime":"2026-12-26T03:14:34.703+01:00","posSwVersion":"pili-pos/1.0.0","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","bookingPeriodId":"eb35cd42-9ee7-40d2-a86c-c480170fa579","bookingDate":"2026-12-25","ticketMedium":"PAPER","employeeId":"12345678958","transaction":{"transactionLines":[{"lineType":"SINGLE_PRODUCT","mainProduct":{"productId":"1","productName":"Maki saumon","departmentId":"1","departmentName":"1","quantity":1.0,"quantityType":"PIECE","unitPrice":12.0,"vats":[{"label":"B","price":12.0}]},"lineTotal":12.0}],"transactionTotal":12.0},"financials":[{"id":"1","name":"Cash","type":"CASH","inputMethod":"MANUAL","amount":12.0,"amountType":"PAYMENT"}]}','{"posId":"CFOD0061234567","posFiscalTicketNo":1,"posDateTime":"2026-12-26T03:14:34.703+01:00","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","eventOperation":"SALE","fdmRef":{"fdmId":"MCK00000001","fdmDateTime":"2026-12-26T02:14:34Z","eventLabel":"N","eventCounter":1,"totalCounter":1},"fdmSwVersion":"MOCK-FDM-1.0","digitalSignature":"bW9jay1zaWctMS0xLTE3OTgyNTEyNzQ=","shortSignature":"d7425413eeedfcc592a18acef7cc012661d8c609","verificationUrl":"https://www.gs2.be/M0000100001AbCdEfGhI","vatCalc":[{"label":"B","rate":12.0,"taxableAmount":10.71,"vatAmount":1.29,"totalAmount":12.0,"outOfScope":false}],"bufferCapacityUsed":1.2,"warnings":[],"informations":[],"footer":[]}','MCK00000001','2026-12-26T02:14:34Z','N','d7425413eeedfcc592a18acef7cc012661d8c609','https://www.gs2.be/M0000100001AbCdEfGhI','2026-12-26 02:14:34',0,NULL);
INSERT INTO "fiscal_events" VALUES(2,'R',1,NULL,'CFOD0061234567','POS1','12345678958','{"language":"FR","vatNo":"BE0499999960","estNo":"2123456791","posId":"CFOD0061234567","posFiscalTicketNo":1,"posDateTime":"2026-12-26T03:14:34.744+01:00","posSwVersion":"pili-pos/1.0.0","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","bookingPeriodId":"eb35cd42-9ee7-40d2-a86c-c480170fa579","bookingDate":"2026-12-25","ticketMedium":"PAPER","employeeId":"12345678958","reportNo":1,"reportBookingDate":"2026-12-25","posDevices":[{"posId":"CFOD0061234567","terminalId":"POS1","firstPosDateTime":"2026-12-26T03:14:34.703+01:00","lastPosDateTime":"2026-12-26T03:14:34.703+01:00"}],"fdmDevices":[{"fdmId":"MCK00000001","firstFdmDateTime":"2026-12-26T02:14:34Z","firstTotalCounter":1,"lastFdmDateTime":"2026-12-26T02:14:34Z","lastTotalCounter":1}],"turnover":{"transactions":[{"eventLabel":"N","ticketCount":1,"amount":12.0}],"departments":[{"departmentId":"1","departmentName":"1","amount":12.0}],"vats":[{"label":"B","rate":12.0,"taxableAmount":10.71,"vatAmount":1.29,"totalAmount":12.0}],"payments":[{"id":"1","name":"Cash","type":"CASH","amount":[{"type":"PAYMENT","normalAmount":12.0,"negativeCorrections":0.0,"positiveCorrections":0.0,"correctionsCount":0,"totalAmount":12.0}]}],"drawersOpenCount":0,"negQuantities":[],"priceChanges":[],"invoices":[]}}','{"posId":"CFOD0061234567","posFiscalTicketNo":1,"posDateTime":"2026-12-26T03:14:34.744+01:00","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","eventOperation":"REPORT_TURNOVER_Z","fdmRef":{"fdmId":"MCK00000001","fdmDateTime":"2026-12-26T02:14:34Z","eventLabel":"R","eventCounter":1,"totalCounter":2},"fdmSwVersion":"MOCK-FDM-1.0","digitalSignature":"bW9jay1zaWctMS0yLTE3OTgyNTEyNzQ=","shortSignature":null,"verificationUrl":null,"vatCalc":null,"bufferCapacityUsed":1.2,"warnings":[],"informations":[],"footer":[]}','MCK00000001','2026-12-26T02:14:34Z','R',NULL,NULL,'2026-12-26 02:14:34',0,NULL);
INSERT INTO "fiscal_events" VALUES(3,'R',2,NULL,'CFOD0061234567','POS1','12345678958','{"language":"FR","vatNo":"BE0499999960","estNo":"2123456791","posId":"CFOD0061234567","posFiscalTicketNo":2,"posDateTime":"2026-12-26T03:14:34.744+01:00","posSwVersion":"pili-pos/1.0.0","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","bookingPeriodId":"eb35cd42-9ee7-40d2-a86c-c480170fa579","bookingDate":"2026-12-25","ticketMedium":"PAPER","employeeId":"12345678958","reportNo":1,"reportBookingDate":"2026-12-25","posDevices":[{"posId":"CFOD0061234567","terminalId":"POS1","firstPosDateTime":"2026-12-26T03:14:34.703+01:00","lastPosDateTime":"2026-12-26T03:14:34.703+01:00"}],"fdmDevices":[{"fdmId":"MCK00000001","firstFdmDateTime":"2026-12-26T02:14:34Z","firstTotalCounter":1,"lastFdmDateTime":"2026-12-26T02:14:34Z","lastTotalCounter":1}],"users":[{"employeeId":"12345678958","totalAmount":12.0,"firstPosDateTime":"2026-12-26T03:14:34.703+01:00","lastPosDateTime":"2026-12-26T03:14:34.703+01:00","socialEvents":[],"payments":[{"id":"1","name":"Cash","type":"CASH","amount":[{"type":"PAYMENT","normalAmount":12.0,"negativeCorrections":0.0,"positiveCorrections":0.0,"correctionsCount":0,"totalAmount":12.0}]}]}]}','{"posId":"CFOD0061234567","posFiscalTicketNo":2,"posDateTime":"2026-12-26T03:14:34.744+01:00","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","eventOperation":"REPORT_USER_Z","fdmRef":{"fdmId":"MCK00000001","fdmDateTime":"2026-12-26T02:14:34Z","eventLabel":"R","eventCounter":2,"totalCounter":3},"fdmSwVersion":"MOCK-FDM-1.0","digitalSignature":"bW9jay1zaWctMi0zLTE3OTgyNTEyNzQ=","shortSignature":null,"verificationUrl":null,"vatCalc":null,"bufferCapacityUsed":1.2,"warnings":[],"informations":[],"footer":[]}','MCK00000001','2026-12-26T02:14:34Z','R',NULL,NULL,'2026-12-26 02:14:34',0,NULL);
INSERT INTO "fiscal_events" VALUES(4,'N',2,2,'CFOD0061234567','POS1','12345678958','{"language":"FR","vatNo":"BE0499999960","estNo":"2123456791","posId":"CFOD0061234567","posFiscalTicketNo":2,"posDateTime":"2026-12-26T03:14:34.786+01:00","posSwVersion":"pili-pos/1.0.0","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","bookingPeriodId":"610ef7ee-0409-43bb-a083-ad190c84f4fc","bookingDate":"2026-12-25","ticketMedium":"PAPER","employeeId":"12345678958","transaction":{"transactionLines":[{"lineType":"SINGLE_PRODUCT","mainProduct":{"productId":"1","productName":"Maki saumon","departmentId":"1","departmentName":"1","quantity":2.0,"quantityType":"PIECE","unitPrice":12.0,"vats":[{"label":"B","price":24.0}]},"lineTotal":24.0},{"lineType":"SINGLE_PRODUCT","mainProduct":{"productId":"2","productName":"Biere","departmentId":"1","departmentName":"1","quantity":2.0,"quantityType":"PIECE","unitPrice":4.5,"vats":[{"label":"A","price":9.0}]},"lineTotal":9.0}],"transactionTotal":33.0},"financials":[{"id":"1","name":"Cash","type":"CASH","inputMethod":"MANUAL","amount":33.0,"amountType":"PAYMENT"}]}','{"posId":"CFOD0061234567","posFiscalTicketNo":2,"posDateTime":"2026-12-26T03:14:34.786+01:00","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","eventOperation":"SALE","fdmRef":{"fdmId":"MCK00000001","fdmDateTime":"2026-12-26T02:14:34Z","eventLabel":"N","eventCounter":2,"totalCounter":4},"fdmSwVersion":"MOCK-FDM-1.0","digitalSignature":"bW9jay1zaWctMi00LTE3OTgyNTEyNzQ=","shortSignature":"f5afd28f4d82195ddab1ca1356a73599542524c2","verificationUrl":"https://www.gs2.be/M0000200004AbCdEfGhI","vatCalc":[{"label":"B","rate":12.0,"taxableAmount":21.43,"vatAmount":2.57,"totalAmount":24.0,"outOfScope":false},{"label":"A","rate":21.0,"taxableAmount":7.44,"vatAmount":1.56,"totalAmount":9.0,"outOfScope":false}],"bufferCapacityUsed":1.2,"warnings":[],"informations":[],"footer":[]}','MCK00000001','2026-12-26T02:14:34Z','N','f5afd28f4d82195ddab1ca1356a73599542524c2','https://www.gs2.be/M0000200004AbCdEfGhI','2026-12-26 02:14:34',0,NULL);
INSERT INTO "fiscal_events" VALUES(5,'N',3,3,'CFOD0061234567','POS1','12345678958','{"language":"FR","vatNo":"BE0499999960","estNo":"2123456791","posId":"CFOD0061234567","posFiscalTicketNo":3,"posDateTime":"2026-12-26T03:14:34.797+01:00","posSwVersion":"pili-pos/1.0.0","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","bookingPeriodId":"610ef7ee-0409-43bb-a083-ad190c84f4fc","bookingDate":"2026-12-25","ticketMedium":"PAPER","employeeId":"12345678958","costCenter":{"id":"T03","type":"TABLE","reference":"O3"},"transaction":{"transactionLines":[{"lineType":"SINGLE_PRODUCT","mainProduct":{"productId":"1","productName":"Maki saumon","departmentId":"1","departmentName":"1","quantity":1.0,"quantityType":"PIECE","unitPrice":12.0,"vats":[{"label":"B","price":12.0}]},"lineTotal":12.0},{"lineType":"SINGLE_PRODUCT","mainProduct":{"productId":"2","productName":"Biere","departmentId":"1","departmentName":"1","quantity":1.0,"quantityType":"PIECE","unitPrice":4.5,"vats":[{"label":"A","price":4.5}]},"lineTotal":4.5}],"transactionTotal":16.5},"financials":[{"id":"2","name":"Card","type":"CARD_DEBIT","inputMethod":"MANUAL","amount":16.5,"amountType":"PAYMENT"}]}','{"posId":"CFOD0061234567","posFiscalTicketNo":3,"posDateTime":"2026-12-26T03:14:34.797+01:00","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","eventOperation":"SALE","fdmRef":{"fdmId":"MCK00000001","fdmDateTime":"2026-12-26T02:14:34Z","eventLabel":"N","eventCounter":3,"totalCounter":5},"fdmSwVersion":"MOCK-FDM-1.0","digitalSignature":"bW9jay1zaWctMy01LTE3OTgyNTEyNzQ=","shortSignature":"697eb6b6364a1663bc9ee09e1d386cc715fd4860","verificationUrl":"https://www.gs2.be/M0000300005AbCdEfGhI","vatCalc":[{"label":"B","rate":12.0,"taxableAmount":10.71,"vatAmount":1.29,"totalAmount":12.0,"outOfScope":false},{"label":"A","rate":21.0,"taxableAmount":3.72,"vatAmount":0.78,"totalAmount":4.5,"outOfScope":false}],"bufferCapacityUsed":1.2,"warnings":[],"informations":[],"footer":[]}','MCK00000001','2026-12-26T02:14:34Z','N','697eb6b6364a1663bc9ee09e1d386cc715fd4860','https://www.gs2.be/M0000300005AbCdEfGhI','2026-12-26 02:14:34',0,NULL);
INSERT INTO "fiscal_events" VALUES(6,'N',4,4,'CFOD0061234567','POS1','12345678958','{"language":"FR","vatNo":"BE0499999960","estNo":"2123456791","posId":"CFOD0061234567","posFiscalTicketNo":4,"posDateTime":"2026-12-26T03:14:34.806+01:00","posSwVersion":"pili-pos/1.0.0","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","bookingPeriodId":"610ef7ee-0409-43bb-a083-ad190c84f4fc","bookingDate":"2026-12-25","ticketMedium":"PAPER","employeeId":"12345678958","fdmRef":{"fdmId":"MCK00000001","fdmDateTime":"2026-12-26T02:14:34Z","eventLabel":"N","eventCounter":2,"totalCounter":4},"transaction":{"transactionLines":[{"lineType":"SINGLE_PRODUCT","mainProduct":{"productId":"2","productName":"Biere","departmentId":"1","departmentName":"1","quantity":-1.0,"quantityType":"PIECE","negQuantityReason":"REFUND","unitPrice":4.5,"vats":[{"label":"A","price":-4.5}]},"lineTotal":-4.5}],"transactionTotal":-4.5},"financials":[{"id":"1","name":"Cash","type":"CASH","inputMethod":"MANUAL","amount":-4.5,"amountType":"PAYMENT"}]}','{"posId":"CFOD0061234567","posFiscalTicketNo":4,"posDateTime":"2026-12-26T03:14:34.806+01:00","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","eventOperation":"SALE","fdmRef":{"fdmId":"MCK00000001","fdmDateTime":"2026-12-26T02:14:34Z","eventLabel":"N","eventCounter":4,"totalCounter":6},"fdmSwVersion":"MOCK-FDM-1.0","digitalSignature":"bW9jay1zaWctNC02LTE3OTgyNTEyNzQ=","shortSignature":"fe5ea5dd600bd10f08a28d5c2657b91838a5a73e","verificationUrl":"https://www.gs2.be/M0000400006AbCdEfGhI","vatCalc":[{"label":"A","rate":21.0,"taxableAmount":-3.72,"vatAmount":-0.78,"totalAmount":-4.5,"outOfScope":false}],"bufferCapacityUsed":1.2,"warnings":[],"informations":[],"footer":[]}','MCK00000001','2026-12-26T02:14:34Z','N','fe5ea5dd600bd10f08a28d5c2657b91838a5a73e','https://www.gs2.be/M0000400006AbCdEfGhI','2026-12-26 02:14:34',0,NULL);
INSERT INTO "fiscal_events" VALUES(7,'P',1,5,'CFOD0061234567','POS1','12345678958','{"language":"FR","vatNo":"BE0499999960","estNo":"2123456791","posId":"CFOD0061234567","posFiscalTicketNo":1,"posDateTime":"2026-12-26T03:14:34.815+01:00","posSwVersion":"pili-pos/1.0.0","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","bookingPeriodId":"610ef7ee-0409-43bb-a083-ad190c84f4fc","bookingDate":"2026-12-25","ticketMedium":"NONE","employeeId":"12345678958","costCenter":{"id":"T05","type":"TABLE","reference":"O5"},"transaction":{"transactionLines":[{"lineType":"SINGLE_PRODUCT","mainProduct":{"productId":"1","productName":"Maki saumon","departmentId":"1","departmentName":"1","quantity":3.0,"quantityType":"PIECE","unitPrice":12.0,"vats":[{"label":"B","price":36.0}]},"lineTotal":36.0}],"transactionTotal":36.0}}','{"posId":"CFOD0061234567","posFiscalTicketNo":1,"posDateTime":"2026-12-26T03:14:34.815+01:00","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","eventOperation":"ORDER","fdmRef":{"fdmId":"MCK00000001","fdmDateTime":"2026-12-26T02:14:34Z","eventLabel":"P","eventCounter":1,"totalCounter":7},"fdmSwVersion":"MOCK-FDM-1.0","digitalSignature":"bW9jay1zaWctMS03LTE3OTgyNTEyNzQ=","shortSignature":null,"verificationUrl":null,"vatCalc":null,"bufferCapacityUsed":1.2,"warnings":[],"informations":[],"footer":[]}','MCK00000001','2026-12-26T02:14:34Z','P',NULL,NULL,'2026-12-26 02:14:34',0,NULL);
CREATE TABLE gift_voucher_movements (
    id INTEGER PRIMARY KEY,
    voucher_id INTEGER NOT NULL REFERENCES gift_vouchers(id),
    -- issue +face, redeem -x, cancel -balance.
    kind TEXT NOT NULL CHECK(kind IN ('issue','redeem','cancel')),
    amount_cents INTEGER NOT NULL,
    fiscal_event_id INTEGER NOT NULL REFERENCES fiscal_events(id),
    order_id INTEGER,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE gift_voucher_prints (
    id INTEGER PRIMARY KEY,
    voucher_id INTEGER NOT NULL REFERENCES gift_vouchers(id),
    kind TEXT NOT NULL CHECK(kind IN ('original','duplicate','balance')),
    printed_by TEXT,
    printed_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE gift_vouchers (
    id INTEGER PRIMARY KEY,
    -- 12 digits: 10 random + 2 check digits (97 - n mod 97).
    code TEXT NOT NULL UNIQUE,
    face_value_cents INTEGER NOT NULL CHECK(face_value_cents > 0),
    issued_on TEXT NOT NULL,
    expires_on TEXT NOT NULL,
    training INTEGER NOT NULL CHECK(training IN (0,1)),
    issue_event_id INTEGER NOT NULL REFERENCES fiscal_events(id),
    issue_order_id INTEGER NOT NULL,
    issue_line_id INTEGER NOT NULL UNIQUE,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE hubrise_cash_payment_refs (
    ref TEXT PRIMARY KEY
);
INSERT INTO "hubrise_cash_payment_refs" VALUES('CASH');
INSERT INTO "hubrise_cash_payment_refs" VALUES('CSH');
CREATE TABLE hubrise_channels (
    -- Lower-cased HubRise `channel`; 'webshop' stands for orders
    -- without one.
    channel TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK(kind IN ('platform','webshop')),
    -- FDM payment type of a prepaid order.
    payment_type TEXT NOT NULL CHECK(payment_type IN ('APP','ONLINE')),
    -- 'include': the order's charges are sold lines; 'exclude': the
    -- platform keeps them, they are not the restaurant's turnover.
    charge_policy TEXT NOT NULL DEFAULT 'include'
        CHECK(charge_policy IN ('include','exclude'))
);
INSERT INTO "hubrise_channels" VALUES('deliveroo','platform','APP','include');
INSERT INTO "hubrise_channels" VALUES('uber eats','platform','APP','include');
INSERT INTO "hubrise_channels" VALUES('just eat takeaway','platform','APP','include');
INSERT INTO "hubrise_channels" VALUES('takeaway.com','platform','APP','include');
INSERT INTO "hubrise_channels" VALUES('website','webshop','ONLINE','include');
INSERT INTO "hubrise_channels" VALUES('webshop','webshop','ONLINE','include');
INSERT INTO "hubrise_channels" VALUES('other','platform','APP','include');
CREATE TABLE hubrise_connection (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    access_token TEXT NOT NULL,
    account_id TEXT NOT NULL,
    account_name TEXT NOT NULL,
    location_id TEXT NOT NULL,
    location_name TEXT NOT NULL,
    catalog_id TEXT NOT NULL,
    catalog_name TEXT,
    customer_list_id TEXT,
    customer_list_name TEXT,
    scope TEXT NOT NULL,
    base_url TEXT NOT NULL,
    connected_at TEXT NOT NULL DEFAULT (datetime('now')),
    last_poll_at TEXT,
    last_event_cursor TEXT,
    last_catalog_sync_at TEXT
, auth_error_at TEXT, last_error TEXT, callback_registered_at TEXT);
CREATE TABLE hubrise_events (
    id TEXT PRIMARY KEY,
    resource_type TEXT NOT NULL,
    event_type TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    received_at TEXT NOT NULL DEFAULT (datetime('now')),
    processed_at TEXT,
    error_msg TEXT
, attempts INTEGER NOT NULL DEFAULT 0, parked_at TEXT);
CREATE TABLE hubrise_inventory_sync (
    menu_item_id INTEGER PRIMARY KEY REFERENCES menu_items(id),
    sku_ref TEXT NOT NULL,
    dirty INTEGER NOT NULL DEFAULT 1,
    version INTEGER NOT NULL DEFAULT 1,
    attempts INTEGER NOT NULL DEFAULT 0,
    next_attempt_at TEXT,
    last_attempt_at TEXT,
    parked_at TEXT,
    error_msg TEXT,
    synced_at TEXT
);
CREATE TABLE hubrise_outbox (
    id INTEGER PRIMARY KEY,
    order_id INTEGER NOT NULL,
    body_json TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    attempts INTEGER NOT NULL DEFAULT 0,
    last_attempt_at TEXT,
    sent_at TEXT,
    error_msg TEXT
, kind TEXT NOT NULL DEFAULT 'create_order'
    CHECK(kind IN ('create_order', 'patch_order')), hubrise_order_id TEXT, private_ref TEXT, next_attempt_at TEXT, parked_at TEXT);
CREATE TABLE integration_switch_log (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    enabled INTEGER NOT NULL CHECK(enabled IN (0, 1)),
    source TEXT NOT NULL CHECK(source IN ('config', 'admin')),
    changed_by TEXT,
    changed_at TEXT NOT NULL DEFAULT (datetime('now'))
);
INSERT INTO "integration_switch_log" VALUES(1,'hubrise',0,'config',NULL,'2026-12-26 02:14:34');
CREATE TABLE integration_switches (
    name TEXT PRIMARY KEY CHECK(name IN ('hubrise')),
    enabled INTEGER NOT NULL CHECK(enabled IN (0, 1)),
    -- The value pos.json had at the last start-up.
    config_value INTEGER NOT NULL CHECK(config_value IN (0, 1)),
    changed_at TEXT NOT NULL,
    -- INSZ of the admin, NULL for a pos.json change.
    changed_by TEXT
);
INSERT INTO "integration_switches" VALUES('hubrise',0,0,'2026-12-26 02:14:34',NULL);
CREATE TABLE invoice_sales (
    invoice_id INTEGER NOT NULL REFERENCES invoices(id),
    -- One sale is invoiced at most once (V11-D4).
    sale_fiscal_event_id INTEGER NOT NULL UNIQUE REFERENCES fiscal_events(id),
    position INTEGER NOT NULL,
    PRIMARY KEY (invoice_id, position)
);
CREATE TABLE invoices (
    id INTEGER PRIMARY KEY,
    -- One continuous counter over all invoices, never reset (AM art. 32).
    invoice_seq INTEGER NOT NULL UNIQUE,
    invoice_no TEXT NOT NULL UNIQUE,
    fiscal_event_id INTEGER NOT NULL UNIQUE REFERENCES fiscal_events(id),
    customer_id INTEGER REFERENCES b2b_customers(id),
    -- The customer as printed (name, address, VAT number), frozen at signing.
    customer_json TEXT NOT NULL,
    issue_date TEXT NOT NULL,
    total_cents INTEGER NOT NULL,
    -- {"A": {"base": n, "vat": n, "total": n}, ...} in cents, per VAT label.
    vat_json TEXT NOT NULL,
    created_by TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE kitchen_slip_entries (
    entry_id INTEGER PRIMARY KEY REFERENCES order_entries(id),
    course INTEGER NOT NULL CHECK(course BETWEEN 0 AND 3),
    printed_at TEXT NOT NULL DEFAULT (datetime('now')),
    slip TEXT NOT NULL CHECK(slip IN ('immediate','release','sale'))
);
CREATE TABLE languages (
    code TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    active INTEGER NOT NULL DEFAULT 1
);
INSERT INTO "languages" VALUES('fr','Français',1);
INSERT INTO "languages" VALUES('nl','Nederlands',1);
INSERT INTO "languages" VALUES('en','English',1);
INSERT INTO "languages" VALUES('zh','中文',1);
INSERT INTO "languages" VALUES('de','Deutsch',1);
CREATE TABLE late_sign_answers (
    pending_sign_id INTEGER PRIMARY KEY REFERENCES pending_signs(id),
    archived_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    claimed_at TEXT
);
CREATE TABLE menu_change_log (
    id INTEGER PRIMARY KEY,
    entity_type TEXT NOT NULL
        CHECK(entity_type IN ('category','product','modifier_group','modifier')),
    entity_id INTEGER NOT NULL,
    action TEXT NOT NULL CHECK(action IN ('create','update')),
    before_json TEXT,
    after_json TEXT NOT NULL,
    changed_by TEXT NOT NULL,
    changed_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE menu_item_allergens (
    menu_item_id INTEGER NOT NULL REFERENCES menu_items(id),
    allergen TEXT NOT NULL CHECK(allergen IN (
        'gluten','crustaceans','eggs','fish','peanuts','soybeans','milk',
        'nuts','celery','mustard','sesame','sulphites','lupin','molluscs')),
    level TEXT NOT NULL CHECK(level IN ('contains','may_contain')),
    PRIMARY KEY (menu_item_id, allergen)
);
CREATE TABLE menu_item_sold_out (
    menu_item_id INTEGER PRIMARY KEY REFERENCES menu_items(id),
    until TEXT,
    set_by TEXT NOT NULL,
    set_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE menu_items (
    id INTEGER PRIMARY KEY,
    external_id TEXT UNIQUE,
    category_id INTEGER NOT NULL REFERENCES categories(id),
    price_cents INTEGER NOT NULL,
    vat_code TEXT NOT NULL CHECK(vat_code IN ('A','B','C','D','X')),
    vat_category TEXT NOT NULL DEFAULT 'food'
        CHECK(vat_category IN ('food','beverage','zero_rated','out_of_scope')),
    kitchen_printer INTEGER NOT NULL DEFAULT 1,
    sort_order INTEGER NOT NULL DEFAULT 0,
    active INTEGER NOT NULL DEFAULT 1
, vat_code_takeaway TEXT
    CHECK(vat_code_takeaway IS NULL OR vat_code_takeaway IN ('A','B','C','D','X')), open_price INTEGER NOT NULL DEFAULT 0, kind TEXT NOT NULL DEFAULT 'product'
    CHECK(kind IN ('product','charge')), on_pos INTEGER NOT NULL DEFAULT 1, code TEXT, sold_by_weight INTEGER NOT NULL DEFAULT 0, scale_tare_grams INTEGER
    CHECK (scale_tare_grams IS NULL OR scale_tare_grams BETWEEN 0 AND 9999));
INSERT INTO "menu_items" VALUES(1,NULL,1,1200,'B','food',1,0,1,NULL,0,'product',1,NULL,0,NULL);
INSERT INTO "menu_items" VALUES(2,NULL,1,450,'A','food',1,1,1,NULL,0,'product',1,NULL,0,NULL);
INSERT INTO "menu_items" VALUES(990001,'pili:gift-voucher',990000,0,'X','out_of_scope',0,0,0,'X',1,'product',1,NULL,0,NULL);
CREATE TABLE modifier_allergens (
    modifier_id INTEGER NOT NULL REFERENCES modifiers(id),
    allergen TEXT NOT NULL CHECK(allergen IN (
        'gluten','crustaceans','eggs','fish','peanuts','soybeans','milk',
        'nuts','celery','mustard','sesame','sulphites','lupin','molluscs')),
    level TEXT NOT NULL CHECK(level IN ('contains','may_contain')),
    PRIMARY KEY (modifier_id, allergen)
);
CREATE TABLE modifier_groups (
    id INTEGER PRIMARY KEY,
    external_id TEXT UNIQUE,
    min_select INTEGER NOT NULL DEFAULT 0,
    max_select INTEGER NOT NULL DEFAULT 1,
    menu_item_id INTEGER NOT NULL REFERENCES menu_items(id)
, active INTEGER NOT NULL DEFAULT 1, sort_order INTEGER NOT NULL DEFAULT 0);
CREATE TABLE modifiers (
    id INTEGER PRIMARY KEY,
    external_id TEXT UNIQUE,
    group_id INTEGER NOT NULL REFERENCES modifier_groups(id),
    price_cents INTEGER NOT NULL DEFAULT 0,
    sort_order INTEGER NOT NULL DEFAULT 0
, active INTEGER NOT NULL DEFAULT 1);
CREATE TABLE order_course_releases (
    order_id INTEGER NOT NULL REFERENCES orders(id),
    course INTEGER NOT NULL CHECK(course BETWEEN 1 AND 3),
    released_by TEXT,
    released_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (order_id, course)
);
CREATE TABLE order_covers (
    order_id INTEGER PRIMARY KEY REFERENCES orders(id),
    covers INTEGER NOT NULL CHECK(covers BETWEEN 1 AND 30),
    set_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE TABLE order_entries (
    id INTEGER PRIMARY KEY,
    order_id INTEGER NOT NULL REFERENCES orders(id),
    line_id INTEGER NOT NULL,
    menu_item_id INTEGER NOT NULL,
    quantity INTEGER NOT NULL CHECK(quantity <> 0),
    unit_price_cents INTEGER NOT NULL,
    vat_code TEXT NOT NULL CHECK(vat_code IN ('A','B','C','D','X')),
    name TEXT NOT NULL,
    department_id TEXT NOT NULL,
    department_name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('entry','correction','refund')),
    sent_event_id INTEGER REFERENCES fiscal_events(id),
    created_at TEXT NOT NULL
, till_op TEXT
    CHECK (till_op IS NULL OR till_op = 'price_change'), weight_grams INTEGER
    CHECK (weight_grams IS NULL OR weight_grams > 0), weighed_amount_cents INTEGER
    CHECK (weighed_amount_cents IS NULL OR weighed_amount_cents >= 0));
INSERT INTO "order_entries" VALUES(1,1,1,1,1,1200,'B','Maki saumon','1','1','entry',1,'2026-12-26T02:14:34Z',NULL,NULL,NULL);
INSERT INTO "order_entries" VALUES(2,2,2,1,2,1200,'B','Maki saumon','1','1','entry',4,'2026-12-26T02:14:34Z',NULL,NULL,NULL);
INSERT INTO "order_entries" VALUES(3,2,3,2,2,450,'A','Bière','1','1','entry',4,'2026-12-26T02:14:34Z',NULL,NULL,NULL);
INSERT INTO "order_entries" VALUES(4,3,4,1,1,1200,'B','Maki saumon','1','1','entry',5,'2026-12-26T02:14:34Z',NULL,NULL,NULL);
INSERT INTO "order_entries" VALUES(5,3,5,2,1,450,'A','Bière','1','1','entry',5,'2026-12-26T02:14:34Z',NULL,NULL,NULL);
INSERT INTO "order_entries" VALUES(6,4,6,2,-1,450,'A','Bière','1','1','refund',6,'2026-12-26T02:14:34Z',NULL,NULL,NULL);
INSERT INTO "order_entries" VALUES(7,5,7,1,3,1200,'B','Maki saumon','1','1','entry',7,'2026-12-26T02:14:34Z',NULL,NULL,NULL);
INSERT INTO "order_entries" VALUES(8,6,8,2,4,450,'A','Bière','1','1','entry',NULL,'2026-12-26T02:14:34Z',NULL,NULL,NULL);
CREATE TABLE order_line_courses (
    line_id INTEGER PRIMARY KEY,
    order_id INTEGER NOT NULL REFERENCES orders(id),
    course INTEGER NOT NULL CHECK(course BETWEEN 0 AND 3),
    -- INSZ of the operator who set it; NULL when the product's category gave it.
    set_by TEXT,
    set_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE order_lines (
    id INTEGER PRIMARY KEY,
    order_id INTEGER NOT NULL REFERENCES orders(id),
    menu_item_id INTEGER NOT NULL REFERENCES menu_items(id),
    quantity INTEGER NOT NULL DEFAULT 1,
    unit_price_cents INTEGER NOT NULL,
    vat_code TEXT NOT NULL,
    name TEXT NOT NULL,
    modifiers_json TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
, department_id TEXT, department_name TEXT, kitchen_note TEXT, kitchen_note_printed TEXT, weight_grams INTEGER
    CHECK (weight_grams IS NULL OR weight_grams > 0), weighed_amount_cents INTEGER
    CHECK (weighed_amount_cents IS NULL OR weighed_amount_cents >= 0));
INSERT INTO "order_lines" VALUES(1,1,1,1,1200,'B','Maki saumon',NULL,'2026-12-26T02:14:34Z','1','1',NULL,NULL,NULL,NULL);
INSERT INTO "order_lines" VALUES(2,2,1,2,1200,'B','Maki saumon',NULL,'2026-12-26T02:14:34Z','1','1',NULL,NULL,NULL,NULL);
INSERT INTO "order_lines" VALUES(3,2,2,2,450,'A','Bière',NULL,'2026-12-26T02:14:34Z','1','1',NULL,NULL,NULL,NULL);
INSERT INTO "order_lines" VALUES(4,3,1,1,1200,'B','Maki saumon',NULL,'2026-12-26T02:14:34Z','1','1',NULL,NULL,NULL,NULL);
INSERT INTO "order_lines" VALUES(5,3,2,1,450,'A','Bière',NULL,'2026-12-26T02:14:34Z','1','1',NULL,NULL,NULL,NULL);
INSERT INTO "order_lines" VALUES(6,4,2,-1,450,'A','Bière',NULL,'2026-12-26T02:14:34Z','1','1',NULL,NULL,NULL,NULL);
INSERT INTO "order_lines" VALUES(7,5,1,3,1200,'B','Maki saumon',NULL,'2026-12-26T02:14:34Z','1','1',NULL,NULL,NULL,NULL);
INSERT INTO "order_lines" VALUES(8,6,2,4,450,'A','Bière',NULL,'2026-12-26T02:14:34Z','1','1',NULL,NULL,NULL,NULL);
CREATE TABLE order_price_changes (
    id INTEGER PRIMARY KEY,
    order_id INTEGER NOT NULL REFERENCES orders(id),
    entry_id INTEGER NOT NULL REFERENCES order_entries(id),
    line_id INTEGER NOT NULL,
    grouping_id INTEGER NOT NULL CHECK(grouping_id > 0),
    change_id TEXT NOT NULL,
    name TEXT NOT NULL,
    scope TEXT NOT NULL CHECK(scope IN ('LINE','EVENT')),
    change_type TEXT NOT NULL CHECK(change_type IN ('PUBLIC','INTERNAL')),
    amount_cents INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE orders (
    id INTEGER PRIMARY KEY,
    table_number INTEGER,
    order_type TEXT NOT NULL CHECK(order_type IN ('dine_in','takeaway')),
    status TEXT NOT NULL CHECK(status IN ('open','closed','voided')) DEFAULT 'open',
    user_insz TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    closed_at TEXT,
    subtotal_cents INTEGER NOT NULL DEFAULT 0,
    total_cents INTEGER NOT NULL DEFAULT 0,
    hubrise_order_id TEXT,
    is_fiscal INTEGER NOT NULL DEFAULT 1,
    source TEXT NOT NULL DEFAULT 'pos_local',
    hubrise_status TEXT,
    service_type TEXT,
    -- Full HubRise Order payload kept as raw JSON so the webshop
    -- orders view can render items without touching the FK-heavy
    -- fiscal order_lines table. NULL for POS-local (dine-in) rows.
    raw_hubrise_json TEXT
, pre_bill_at TEXT);
INSERT INTO "orders" VALUES(1,NULL,'takeaway','closed','12345678958','2026-12-26T02:14:34Z','2026-12-26 02:14:34',1200,1200,NULL,1,'pos_local',NULL,NULL,NULL,NULL);
INSERT INTO "orders" VALUES(2,NULL,'takeaway','closed','12345678958','2026-12-26T02:14:34Z','2026-12-26 02:14:34',3300,3300,NULL,1,'pos_local',NULL,NULL,NULL,NULL);
INSERT INTO "orders" VALUES(3,3,'dine_in','closed','12345678958','2026-12-26T02:14:34Z','2026-12-26 02:14:34',1650,1650,NULL,1,'pos_local',NULL,NULL,NULL,NULL);
INSERT INTO "orders" VALUES(4,NULL,'takeaway','closed','12345678958','2026-12-26T02:14:34Z','2026-12-26 02:14:34',-450,-450,NULL,1,'pos_local',NULL,NULL,NULL,NULL);
INSERT INTO "orders" VALUES(5,5,'dine_in','open','12345678958','2026-12-26T02:14:34Z',NULL,3600,3600,NULL,1,'pos_local',NULL,NULL,NULL,NULL);
INSERT INTO "orders" VALUES(6,6,'dine_in','open','12345678958','2026-12-26T02:14:34Z',NULL,1800,1800,NULL,1,'pos_local',NULL,NULL,NULL,NULL);
CREATE TABLE original_prints (
    fiscal_event_id INTEGER PRIMARY KEY REFERENCES fiscal_events(id),
    printed_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE TABLE owner_alert_log (
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL CHECK(kind IN ('fdm','printer','terminal','scale','z_missing','online_waiting','test')),
    transition TEXT NOT NULL CHECK(transition IN ('raised','reminder','resolved','test')),
    -- Counts, a booking date or a channel name; never personal data.
    detail TEXT,
    outcome TEXT NOT NULL CHECK(outcome IN ('sent','failed','suppressed')),
    http_status INTEGER,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE owner_settings (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    changed_at TEXT NOT NULL,
    -- INSZ of the manager who set it.
    changed_by TEXT
);
CREATE TABLE owner_settings_log (
    id INTEGER PRIMARY KEY,
    key TEXT NOT NULL,
    value_json TEXT NOT NULL,
    changed_by TEXT,
    changed_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE "payments" (
    id INTEGER PRIMARY KEY,
    order_id INTEGER NOT NULL REFERENCES orders(id),
    method TEXT NOT NULL CHECK(method IN ('cash','card','meal_voucher','other')),
    amount_cents INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
INSERT INTO "payments" VALUES(1,1,'cash',1200,'2026-12-26 02:14:34');
INSERT INTO "payments" VALUES(2,2,'cash',3300,'2026-12-26 02:14:34');
INSERT INTO "payments" VALUES(3,3,'card',1650,'2026-12-26 02:14:34');
INSERT INTO "payments" VALUES(4,4,'cash',-450,'2026-12-26 02:14:34');
CREATE TABLE pending_sign_closures (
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
CREATE TABLE pending_signs (
    id INTEGER PRIMARY KEY,
    event_label TEXT NOT NULL,
    first_ticket_no INTEGER NOT NULL,
    ticket_count INTEGER NOT NULL CHECK (ticket_count IN (1, 2)),
    mutation TEXT NOT NULL,
    is_training INTEGER NOT NULL CHECK (is_training IN (0, 1)),
    request_body TEXT NOT NULL,
    archive_json TEXT NOT NULL,
    kind TEXT NOT NULL,
    subject TEXT NOT NULL,
    order_id INTEGER,
    context_json TEXT NOT NULL,
    user_insz TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'open'
        CHECK (status IN ('open', 'signed', 'refused', 'not_sent')),
    attempts INTEGER NOT NULL DEFAULT 0,
    last_error TEXT,
    fiscal_event_id INTEGER REFERENCES fiscal_events(id),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    resolved_at TEXT
, refusals INTEGER NOT NULL DEFAULT 0
    CHECK (refusals >= 0), refusal_codes TEXT);
INSERT INTO "pending_signs" VALUES(1,'N',1,1,'signSale',0,'{"query":"mutation($data: SaleInput!, $isTraining: Boolean!) { signSale(data: $data, isTraining: $isTraining) { posId posFiscalTicketNo posDateTime terminalId deviceId eventOperation fdmRef { fdmId fdmDateTime eventLabel eventCounter totalCounter } fdmSwVersion digitalSignature shortSignature verificationUrl vatCalc { label rate taxableAmount vatAmount totalAmount outOfScope } bufferCapacityUsed warnings { message extensions { category code showPos } } informations { message extensions { category code showPos } } footer } }","variables":{"data":{"bookingDate":"2026-12-25","bookingPeriodId":"eb35cd42-9ee7-40d2-a86c-c480170fa579","deviceId":"00:1b:44:11:3a:b7","employeeId":"12345678958","estNo":"2123456791","financials":[{"amount":12.0,"amountType":"PAYMENT","id":"1","inputMethod":"MANUAL","name":"Cash","type":"CASH"}],"language":"FR","posDateTime":"2026-12-26T03:14:34.703+01:00","posFiscalTicketNo":1,"posId":"CFOD0061234567","posSwVersion":"pili-pos/1.0.0","terminalId":"POS1","ticketMedium":"PAPER","transaction":{"transactionLines":[{"lineTotal":12.0,"lineType":"SINGLE_PRODUCT","mainProduct":{"departmentId":"1","departmentName":"1","productId":"1","productName":"Maki saumon","quantity":1.0,"quantityType":"PIECE","unitPrice":12.0,"vats":[{"label":"B","price":12.0}]}}],"transactionTotal":12.0},"vatNo":"BE0499999960"},"isTraining":false}}','[{"order_id":1,"user_insz":"12345678958","request_json":"{\"language\":\"FR\",\"vatNo\":\"BE0499999960\",\"estNo\":\"2123456791\",\"posId\":\"CFOD0061234567\",\"posFiscalTicketNo\":1,\"posDateTime\":\"2026-12-26T03:14:34.703+01:00\",\"posSwVersion\":\"pili-pos/1.0.0\",\"terminalId\":\"POS1\",\"deviceId\":\"00:1b:44:11:3a:b7\",\"bookingPeriodId\":\"eb35cd42-9ee7-40d2-a86c-c480170fa579\",\"bookingDate\":\"2026-12-25\",\"ticketMedium\":\"PAPER\",\"employeeId\":\"12345678958\",\"transaction\":{\"transactionLines\":[{\"lineType\":\"SINGLE_PRODUCT\",\"mainProduct\":{\"productId\":\"1\",\"productName\":\"Maki saumon\",\"departmentId\":\"1\",\"departmentName\":\"1\",\"quantity\":1.0,\"quantityType\":\"PIECE\",\"unitPrice\":12.0,\"vats\":[{\"label\":\"B\",\"price\":12.0}]},\"lineTotal\":12.0}],\"transactionTotal\":12.0},\"financials\":[{\"id\":\"1\",\"name\":\"Cash\",\"type\":\"CASH\",\"inputMethod\":\"MANUAL\",\"amount\":12.0,\"amountType\":\"PAYMENT\"}]}","sent_entries":[1,1]}]','sale','1',1,'{"type":"sale","order_id":1,"training":false,"payments":[{"method":"cash","amount_cents":1200}],"cash":true,"delivery":{"medium":"PAPER","email":null},"ticket":{"restaurant_name":"Restaurant Exemple","restaurant_address":"Rue de l''Exemple 1, 4000 Liège","restaurant_vat":"BE0499999960","restaurant_est_no":"2123456791","restaurant_legal_name":"Restaurant Exemple","lines":[{"quantity":1.0,"description":"Maki saumon","unit_price":12.0,"total":12.0,"vat_code":"B"}],"payments":[{"method":"Cash","amount":12.0}],"total":12.0,"is_training":false,"rounding":null,"lang":"fr","operator":"Test","unpaid":false,"original":null},"bar_slip":{"operator_insz":"12345678958","table_number":null},"webshop_order_id":null,"eft_payment_ids":[],"gift_vouchers_issued":[],"gift_voucher_redemptions":[]}','12345678958','signed',0,NULL,1,'2026-12-26T02:14:34.704Z','2026-12-26T02:14:34.741Z',0,NULL);
INSERT INTO "pending_signs" VALUES(2,'R',1,2,'signReportTurnoverZUserZ',0,'{"query":"mutation($turnover: ReportTurnoverZInput!, $user: ReportUserZInput!, $isTraining: Boolean!) { signReportTurnoverZ(data: $turnover, isTraining: $isTraining) { posId posFiscalTicketNo posDateTime terminalId deviceId eventOperation fdmRef { fdmId fdmDateTime eventLabel eventCounter totalCounter } fdmSwVersion digitalSignature shortSignature verificationUrl vatCalc { label rate taxableAmount vatAmount totalAmount outOfScope } bufferCapacityUsed warnings { message extensions { category code showPos } } informations { message extensions { category code showPos } } footer } signReportUserZ(data: $user, isTraining: $isTraining) { posId posFiscalTicketNo posDateTime terminalId deviceId eventOperation fdmRef { fdmId fdmDateTime eventLabel eventCounter totalCounter } fdmSwVersion digitalSignature shortSignature verificationUrl vatCalc { label rate taxableAmount vatAmount totalAmount outOfScope } bufferCapacityUsed warnings { message extensions { category code showPos } } informations { message extensions { category code showPos } } footer } }","variables":{"isTraining":false,"turnover":{"bookingDate":"2026-12-25","bookingPeriodId":"eb35cd42-9ee7-40d2-a86c-c480170fa579","deviceId":"00:1b:44:11:3a:b7","employeeId":"12345678958","estNo":"2123456791","fdmDevices":[{"fdmId":"MCK00000001","firstFdmDateTime":"2026-12-26T02:14:34Z","firstTotalCounter":1,"lastFdmDateTime":"2026-12-26T02:14:34Z","lastTotalCounter":1}],"language":"FR","posDateTime":"2026-12-26T03:14:34.744+01:00","posDevices":[{"firstPosDateTime":"2026-12-26T03:14:34.703+01:00","lastPosDateTime":"2026-12-26T03:14:34.703+01:00","posId":"CFOD0061234567","terminalId":"POS1"}],"posFiscalTicketNo":1,"posId":"CFOD0061234567","posSwVersion":"pili-pos/1.0.0","reportBookingDate":"2026-12-25","reportNo":1,"terminalId":"POS1","ticketMedium":"PAPER","turnover":{"departments":[{"amount":12.0,"departmentId":"1","departmentName":"1"}],"drawersOpenCount":0,"invoices":[],"negQuantities":[],"payments":[{"amount":[{"correctionsCount":0,"negativeCorrections":0.0,"normalAmount":12.0,"positiveCorrections":0.0,"totalAmount":12.0,"type":"PAYMENT"}],"id":"1","name":"Cash","type":"CASH"}],"priceChanges":[],"transactions":[{"amount":12.0,"eventLabel":"N","ticketCount":1}],"vats":[{"label":"B","rate":12.0,"taxableAmount":10.71,"totalAmount":12.0,"vatAmount":1.29}]},"vatNo":"BE0499999960"},"user":{"bookingDate":"2026-12-25","bookingPeriodId":"eb35cd42-9ee7-40d2-a86c-c480170fa579","deviceId":"00:1b:44:11:3a:b7","employeeId":"12345678958","estNo":"2123456791","fdmDevices":[{"fdmId":"MCK00000001","firstFdmDateTime":"2026-12-26T02:14:34Z","firstTotalCounter":1,"lastFdmDateTime":"2026-12-26T02:14:34Z","lastTotalCounter":1}],"language":"FR","posDateTime":"2026-12-26T03:14:34.744+01:00","posDevices":[{"firstPosDateTime":"2026-12-26T03:14:34.703+01:00","lastPosDateTime":"2026-12-26T03:14:34.703+01:00","posId":"CFOD0061234567","terminalId":"POS1"}],"posFiscalTicketNo":2,"posId":"CFOD0061234567","posSwVersion":"pili-pos/1.0.0","reportBookingDate":"2026-12-25","reportNo":1,"terminalId":"POS1","ticketMedium":"PAPER","users":[{"employeeId":"12345678958","firstPosDateTime":"2026-12-26T03:14:34.703+01:00","lastPosDateTime":"2026-12-26T03:14:34.703+01:00","payments":[{"amount":[{"correctionsCount":0,"negativeCorrections":0.0,"normalAmount":12.0,"positiveCorrections":0.0,"totalAmount":12.0,"type":"PAYMENT"}],"id":"1","name":"Cash","type":"CASH"}],"socialEvents":[],"totalAmount":12.0}],"vatNo":"BE0499999960"}}}','[{"order_id":null,"user_insz":"12345678958","request_json":"{\"language\":\"FR\",\"vatNo\":\"BE0499999960\",\"estNo\":\"2123456791\",\"posId\":\"CFOD0061234567\",\"posFiscalTicketNo\":1,\"posDateTime\":\"2026-12-26T03:14:34.744+01:00\",\"posSwVersion\":\"pili-pos/1.0.0\",\"terminalId\":\"POS1\",\"deviceId\":\"00:1b:44:11:3a:b7\",\"bookingPeriodId\":\"eb35cd42-9ee7-40d2-a86c-c480170fa579\",\"bookingDate\":\"2026-12-25\",\"ticketMedium\":\"PAPER\",\"employeeId\":\"12345678958\",\"reportNo\":1,\"reportBookingDate\":\"2026-12-25\",\"posDevices\":[{\"posId\":\"CFOD0061234567\",\"terminalId\":\"POS1\",\"firstPosDateTime\":\"2026-12-26T03:14:34.703+01:00\",\"lastPosDateTime\":\"2026-12-26T03:14:34.703+01:00\"}],\"fdmDevices\":[{\"fdmId\":\"MCK00000001\",\"firstFdmDateTime\":\"2026-12-26T02:14:34Z\",\"firstTotalCounter\":1,\"lastFdmDateTime\":\"2026-12-26T02:14:34Z\",\"lastTotalCounter\":1}],\"turnover\":{\"transactions\":[{\"eventLabel\":\"N\",\"ticketCount\":1,\"amount\":12.0}],\"departments\":[{\"departmentId\":\"1\",\"departmentName\":\"1\",\"amount\":12.0}],\"vats\":[{\"label\":\"B\",\"rate\":12.0,\"taxableAmount\":10.71,\"vatAmount\":1.29,\"totalAmount\":12.0}],\"payments\":[{\"id\":\"1\",\"name\":\"Cash\",\"type\":\"CASH\",\"amount\":[{\"type\":\"PAYMENT\",\"normalAmount\":12.0,\"negativeCorrections\":0.0,\"positiveCorrections\":0.0,\"correctionsCount\":0,\"totalAmount\":12.0}]}],\"drawersOpenCount\":0,\"negQuantities\":[],\"priceChanges\":[],\"invoices\":[]}}","sent_entries":null},{"order_id":null,"user_insz":"12345678958","request_json":"{\"language\":\"FR\",\"vatNo\":\"BE0499999960\",\"estNo\":\"2123456791\",\"posId\":\"CFOD0061234567\",\"posFiscalTicketNo\":2,\"posDateTime\":\"2026-12-26T03:14:34.744+01:00\",\"posSwVersion\":\"pili-pos/1.0.0\",\"terminalId\":\"POS1\",\"deviceId\":\"00:1b:44:11:3a:b7\",\"bookingPeriodId\":\"eb35cd42-9ee7-40d2-a86c-c480170fa579\",\"bookingDate\":\"2026-12-25\",\"ticketMedium\":\"PAPER\",\"employeeId\":\"12345678958\",\"reportNo\":1,\"reportBookingDate\":\"2026-12-25\",\"posDevices\":[{\"posId\":\"CFOD0061234567\",\"terminalId\":\"POS1\",\"firstPosDateTime\":\"2026-12-26T03:14:34.703+01:00\",\"lastPosDateTime\":\"2026-12-26T03:14:34.703+01:00\"}],\"fdmDevices\":[{\"fdmId\":\"MCK00000001\",\"firstFdmDateTime\":\"2026-12-26T02:14:34Z\",\"firstTotalCounter\":1,\"lastFdmDateTime\":\"2026-12-26T02:14:34Z\",\"lastTotalCounter\":1}],\"users\":[{\"employeeId\":\"12345678958\",\"totalAmount\":12.0,\"firstPosDateTime\":\"2026-12-26T03:14:34.703+01:00\",\"lastPosDateTime\":\"2026-12-26T03:14:34.703+01:00\",\"socialEvents\":[],\"payments\":[{\"id\":\"1\",\"name\":\"Cash\",\"type\":\"CASH\",\"amount\":[{\"type\":\"PAYMENT\",\"normalAmount\":12.0,\"negativeCorrections\":0.0,\"positiveCorrections\":0.0,\"correctionsCount\":0,\"totalAmount\":12.0}]}]}]}","sent_entries":null}]','report_z','z',NULL,'{"type":"report_z","period_id":"eb35cd42-9ee7-40d2-a86c-c480170fa579","booking_date":"2026-12-25","report_no":1,"training":false,"print":{"report_type":"Z","report_no":1,"restaurant_name":"Restaurant Exemple","restaurant_address":"Rue de l''Exemple 1, 4000 Liège","restaurant_vat":"BE0499999960","pos_id":"CFOD0061234567","terminal_id":"POS1","report_date":"2026-12-25","first_datetime":"2026-12-26T03:14:34.703+01:00","last_datetime":"2026-12-26T03:14:34.703+01:00","employee_insz":"12345678958","is_training":false,"event_totals":[{"label":"N","count":1,"amount_cents":1200}],"vat_totals":[{"code":"B","rate":12.0,"total_incl_cents":1200,"vat_cents":129}],"payment_totals":[{"method":"Cash","count":1,"amount_cents":1200}],"grand_total_cents":1200,"drawer_opens":0,"fdm_id":"MCK00000001","fdm_datetime":null,"short_signature":null,"ticket_number":1,"lang":"fr","details":{"restaurant_est_no":"2123456791","booking_period_id":"eb35cd42-9ee7-40d2-a86c-c480170fa579","created_at":"26/12/26 03:14:34","fdm_first_event":[1,"2026-12-26T02:14:34Z"],"fdm_last_event":[1,"2026-12-26T02:14:34Z"],"departments":[["1",1200]],"corrections_cents":0,"refunds":[0,0],"training":[0,0],"line_reductions":[0,0],"event_reductions":[0,0],"invoices":[],"rounding_cents":0,"payment_corrections":[0,0]}},"user_print":{"report_type":"Z","report_no":1,"restaurant_name":"Restaurant Exemple","restaurant_address":"Rue de l''Exemple 1, 4000 Liège","restaurant_vat":"BE0499999960","terminal_id":"POS1","report_date":"2026-12-25","employee_insz":"12345678958","is_training":false,"users":[{"insz":"12345678958","first_datetime":"2026-12-26T03:14:34.703+01:00","last_datetime":"2026-12-26T03:14:34.703+01:00","total_cents":1200,"payments":[{"method":"Cash","count":1,"amount_cents":1200}],"social_events":[]}],"fdm_id":null,"fdm_datetime":null,"short_signature":null,"ticket_number":2,"lang":"fr"}}','12345678958','signed',0,NULL,2,'2026-12-26T02:14:34.745Z','2026-12-26T02:14:34.749Z',0,NULL);
INSERT INTO "pending_signs" VALUES(3,'N',2,1,'signSale',0,'{"query":"mutation($data: SaleInput!, $isTraining: Boolean!) { signSale(data: $data, isTraining: $isTraining) { posId posFiscalTicketNo posDateTime terminalId deviceId eventOperation fdmRef { fdmId fdmDateTime eventLabel eventCounter totalCounter } fdmSwVersion digitalSignature shortSignature verificationUrl vatCalc { label rate taxableAmount vatAmount totalAmount outOfScope } bufferCapacityUsed warnings { message extensions { category code showPos } } informations { message extensions { category code showPos } } footer } }","variables":{"data":{"bookingDate":"2026-12-25","bookingPeriodId":"610ef7ee-0409-43bb-a083-ad190c84f4fc","deviceId":"00:1b:44:11:3a:b7","employeeId":"12345678958","estNo":"2123456791","financials":[{"amount":33.0,"amountType":"PAYMENT","id":"1","inputMethod":"MANUAL","name":"Cash","type":"CASH"}],"language":"FR","posDateTime":"2026-12-26T03:14:34.786+01:00","posFiscalTicketNo":2,"posId":"CFOD0061234567","posSwVersion":"pili-pos/1.0.0","terminalId":"POS1","ticketMedium":"PAPER","transaction":{"transactionLines":[{"lineTotal":24.0,"lineType":"SINGLE_PRODUCT","mainProduct":{"departmentId":"1","departmentName":"1","productId":"1","productName":"Maki saumon","quantity":2.0,"quantityType":"PIECE","unitPrice":12.0,"vats":[{"label":"B","price":24.0}]}},{"lineTotal":9.0,"lineType":"SINGLE_PRODUCT","mainProduct":{"departmentId":"1","departmentName":"1","productId":"2","productName":"Biere","quantity":2.0,"quantityType":"PIECE","unitPrice":4.5,"vats":[{"label":"A","price":9.0}]}}],"transactionTotal":33.0},"vatNo":"BE0499999960"},"isTraining":false}}','[{"order_id":2,"user_insz":"12345678958","request_json":"{\"language\":\"FR\",\"vatNo\":\"BE0499999960\",\"estNo\":\"2123456791\",\"posId\":\"CFOD0061234567\",\"posFiscalTicketNo\":2,\"posDateTime\":\"2026-12-26T03:14:34.786+01:00\",\"posSwVersion\":\"pili-pos/1.0.0\",\"terminalId\":\"POS1\",\"deviceId\":\"00:1b:44:11:3a:b7\",\"bookingPeriodId\":\"610ef7ee-0409-43bb-a083-ad190c84f4fc\",\"bookingDate\":\"2026-12-25\",\"ticketMedium\":\"PAPER\",\"employeeId\":\"12345678958\",\"transaction\":{\"transactionLines\":[{\"lineType\":\"SINGLE_PRODUCT\",\"mainProduct\":{\"productId\":\"1\",\"productName\":\"Maki saumon\",\"departmentId\":\"1\",\"departmentName\":\"1\",\"quantity\":2.0,\"quantityType\":\"PIECE\",\"unitPrice\":12.0,\"vats\":[{\"label\":\"B\",\"price\":24.0}]},\"lineTotal\":24.0},{\"lineType\":\"SINGLE_PRODUCT\",\"mainProduct\":{\"productId\":\"2\",\"productName\":\"Biere\",\"departmentId\":\"1\",\"departmentName\":\"1\",\"quantity\":2.0,\"quantityType\":\"PIECE\",\"unitPrice\":4.5,\"vats\":[{\"label\":\"A\",\"price\":9.0}]},\"lineTotal\":9.0}],\"transactionTotal\":33.0},\"financials\":[{\"id\":\"1\",\"name\":\"Cash\",\"type\":\"CASH\",\"inputMethod\":\"MANUAL\",\"amount\":33.0,\"amountType\":\"PAYMENT\"}]}","sent_entries":[2,3]}]','sale','2',2,'{"type":"sale","order_id":2,"training":false,"payments":[{"method":"cash","amount_cents":3300}],"cash":true,"delivery":{"medium":"PAPER","email":null},"ticket":{"restaurant_name":"Restaurant Exemple","restaurant_address":"Rue de l''Exemple 1, 4000 Liège","restaurant_vat":"BE0499999960","restaurant_est_no":"2123456791","restaurant_legal_name":"Restaurant Exemple","lines":[{"quantity":2.0,"description":"Maki saumon","unit_price":12.0,"total":24.0,"vat_code":"B"},{"quantity":2.0,"description":"Bière","unit_price":4.5,"total":9.0,"vat_code":"A"}],"payments":[{"method":"Cash","amount":33.0}],"total":33.0,"is_training":false,"rounding":null,"lang":"fr","operator":"Test","unpaid":false,"original":null},"bar_slip":{"operator_insz":"12345678958","table_number":null},"webshop_order_id":null,"eft_payment_ids":[],"gift_vouchers_issued":[],"gift_voucher_redemptions":[]}','12345678958','signed',0,NULL,4,'2026-12-26T02:14:34.787Z','2026-12-26T02:14:34.792Z',0,NULL);
INSERT INTO "pending_signs" VALUES(4,'N',3,1,'signSale',0,'{"query":"mutation($data: SaleInput!, $isTraining: Boolean!) { signSale(data: $data, isTraining: $isTraining) { posId posFiscalTicketNo posDateTime terminalId deviceId eventOperation fdmRef { fdmId fdmDateTime eventLabel eventCounter totalCounter } fdmSwVersion digitalSignature shortSignature verificationUrl vatCalc { label rate taxableAmount vatAmount totalAmount outOfScope } bufferCapacityUsed warnings { message extensions { category code showPos } } informations { message extensions { category code showPos } } footer } }","variables":{"data":{"bookingDate":"2026-12-25","bookingPeriodId":"610ef7ee-0409-43bb-a083-ad190c84f4fc","costCenter":{"id":"T03","reference":"O3","type":"TABLE"},"deviceId":"00:1b:44:11:3a:b7","employeeId":"12345678958","estNo":"2123456791","financials":[{"amount":16.5,"amountType":"PAYMENT","id":"2","inputMethod":"MANUAL","name":"Card","type":"CARD_DEBIT"}],"language":"FR","posDateTime":"2026-12-26T03:14:34.797+01:00","posFiscalTicketNo":3,"posId":"CFOD0061234567","posSwVersion":"pili-pos/1.0.0","terminalId":"POS1","ticketMedium":"PAPER","transaction":{"transactionLines":[{"lineTotal":12.0,"lineType":"SINGLE_PRODUCT","mainProduct":{"departmentId":"1","departmentName":"1","productId":"1","productName":"Maki saumon","quantity":1.0,"quantityType":"PIECE","unitPrice":12.0,"vats":[{"label":"B","price":12.0}]}},{"lineTotal":4.5,"lineType":"SINGLE_PRODUCT","mainProduct":{"departmentId":"1","departmentName":"1","productId":"2","productName":"Biere","quantity":1.0,"quantityType":"PIECE","unitPrice":4.5,"vats":[{"label":"A","price":4.5}]}}],"transactionTotal":16.5},"vatNo":"BE0499999960"},"isTraining":false}}','[{"order_id":3,"user_insz":"12345678958","request_json":"{\"language\":\"FR\",\"vatNo\":\"BE0499999960\",\"estNo\":\"2123456791\",\"posId\":\"CFOD0061234567\",\"posFiscalTicketNo\":3,\"posDateTime\":\"2026-12-26T03:14:34.797+01:00\",\"posSwVersion\":\"pili-pos/1.0.0\",\"terminalId\":\"POS1\",\"deviceId\":\"00:1b:44:11:3a:b7\",\"bookingPeriodId\":\"610ef7ee-0409-43bb-a083-ad190c84f4fc\",\"bookingDate\":\"2026-12-25\",\"ticketMedium\":\"PAPER\",\"employeeId\":\"12345678958\",\"costCenter\":{\"id\":\"T03\",\"type\":\"TABLE\",\"reference\":\"O3\"},\"transaction\":{\"transactionLines\":[{\"lineType\":\"SINGLE_PRODUCT\",\"mainProduct\":{\"productId\":\"1\",\"productName\":\"Maki saumon\",\"departmentId\":\"1\",\"departmentName\":\"1\",\"quantity\":1.0,\"quantityType\":\"PIECE\",\"unitPrice\":12.0,\"vats\":[{\"label\":\"B\",\"price\":12.0}]},\"lineTotal\":12.0},{\"lineType\":\"SINGLE_PRODUCT\",\"mainProduct\":{\"productId\":\"2\",\"productName\":\"Biere\",\"departmentId\":\"1\",\"departmentName\":\"1\",\"quantity\":1.0,\"quantityType\":\"PIECE\",\"unitPrice\":4.5,\"vats\":[{\"label\":\"A\",\"price\":4.5}]},\"lineTotal\":4.5}],\"transactionTotal\":16.5},\"financials\":[{\"id\":\"2\",\"name\":\"Card\",\"type\":\"CARD_DEBIT\",\"inputMethod\":\"MANUAL\",\"amount\":16.5,\"amountType\":\"PAYMENT\"}]}","sent_entries":[3,5]}]','sale','3',3,'{"type":"sale","order_id":3,"training":false,"payments":[{"method":"card","amount_cents":1650}],"cash":false,"delivery":{"medium":"PAPER","email":null},"ticket":{"restaurant_name":"Restaurant Exemple","restaurant_address":"Rue de l''Exemple 1, 4000 Liège","restaurant_vat":"BE0499999960","restaurant_est_no":"2123456791","restaurant_legal_name":"Restaurant Exemple","lines":[{"quantity":1.0,"description":"Maki saumon","unit_price":12.0,"total":12.0,"vat_code":"B"},{"quantity":1.0,"description":"Bière","unit_price":4.5,"total":4.5,"vat_code":"A"}],"payments":[{"method":"Card","amount":16.5}],"total":16.5,"is_training":false,"rounding":null,"lang":"fr","operator":"Test","unpaid":false,"original":null},"bar_slip":{"operator_insz":"12345678958","table_number":3},"webshop_order_id":null,"eft_payment_ids":[],"gift_vouchers_issued":[],"gift_voucher_redemptions":[]}','12345678958','signed',0,NULL,5,'2026-12-26T02:14:34.798Z','2026-12-26T02:14:34.803Z',0,NULL);
INSERT INTO "pending_signs" VALUES(5,'N',4,1,'signSale',0,'{"query":"mutation($data: SaleInput!, $isTraining: Boolean!) { signSale(data: $data, isTraining: $isTraining) { posId posFiscalTicketNo posDateTime terminalId deviceId eventOperation fdmRef { fdmId fdmDateTime eventLabel eventCounter totalCounter } fdmSwVersion digitalSignature shortSignature verificationUrl vatCalc { label rate taxableAmount vatAmount totalAmount outOfScope } bufferCapacityUsed warnings { message extensions { category code showPos } } informations { message extensions { category code showPos } } footer } }","variables":{"data":{"bookingDate":"2026-12-25","bookingPeriodId":"610ef7ee-0409-43bb-a083-ad190c84f4fc","deviceId":"00:1b:44:11:3a:b7","employeeId":"12345678958","estNo":"2123456791","fdmRef":{"eventCounter":2,"eventLabel":"N","fdmDateTime":"2026-12-26T02:14:34Z","fdmId":"MCK00000001","totalCounter":4},"financials":[{"amount":-4.5,"amountType":"PAYMENT","id":"1","inputMethod":"MANUAL","name":"Cash","type":"CASH"}],"language":"FR","posDateTime":"2026-12-26T03:14:34.806+01:00","posFiscalTicketNo":4,"posId":"CFOD0061234567","posSwVersion":"pili-pos/1.0.0","terminalId":"POS1","ticketMedium":"PAPER","transaction":{"transactionLines":[{"lineTotal":-4.5,"lineType":"SINGLE_PRODUCT","mainProduct":{"departmentId":"1","departmentName":"1","negQuantityReason":"REFUND","productId":"2","productName":"Biere","quantity":-1.0,"quantityType":"PIECE","unitPrice":4.5,"vats":[{"label":"A","price":-4.5}]}}],"transactionTotal":-4.5},"vatNo":"BE0499999960"},"isTraining":false}}','[{"order_id":4,"user_insz":"12345678958","request_json":"{\"language\":\"FR\",\"vatNo\":\"BE0499999960\",\"estNo\":\"2123456791\",\"posId\":\"CFOD0061234567\",\"posFiscalTicketNo\":4,\"posDateTime\":\"2026-12-26T03:14:34.806+01:00\",\"posSwVersion\":\"pili-pos/1.0.0\",\"terminalId\":\"POS1\",\"deviceId\":\"00:1b:44:11:3a:b7\",\"bookingPeriodId\":\"610ef7ee-0409-43bb-a083-ad190c84f4fc\",\"bookingDate\":\"2026-12-25\",\"ticketMedium\":\"PAPER\",\"employeeId\":\"12345678958\",\"fdmRef\":{\"fdmId\":\"MCK00000001\",\"fdmDateTime\":\"2026-12-26T02:14:34Z\",\"eventLabel\":\"N\",\"eventCounter\":2,\"totalCounter\":4},\"transaction\":{\"transactionLines\":[{\"lineType\":\"SINGLE_PRODUCT\",\"mainProduct\":{\"productId\":\"2\",\"productName\":\"Biere\",\"departmentId\":\"1\",\"departmentName\":\"1\",\"quantity\":-1.0,\"quantityType\":\"PIECE\",\"negQuantityReason\":\"REFUND\",\"unitPrice\":4.5,\"vats\":[{\"label\":\"A\",\"price\":-4.5}]},\"lineTotal\":-4.5}],\"transactionTotal\":-4.5},\"financials\":[{\"id\":\"1\",\"name\":\"Cash\",\"type\":\"CASH\",\"inputMethod\":\"MANUAL\",\"amount\":-4.5,\"amountType\":\"PAYMENT\"}]}","sent_entries":[4,9223372036854775807]}]','refund','4|[(2, None, 1)]',4,'{"type":"refund","refund_order_id":4,"training":false,"method":"cash","total_cents":-450,"open_drawer":true,"delivery":{"medium":"PAPER","email":null},"ticket":{"restaurant_name":"Restaurant Exemple","restaurant_address":"Rue de l''Exemple 1, 4000 Liège","restaurant_vat":"BE0499999960","restaurant_est_no":"2123456791","restaurant_legal_name":"Restaurant Exemple","lines":[{"quantity":-1.0,"description":"Bière","unit_price":4.5,"total":-4.5,"vat_code":"A"}],"payments":[{"method":"Cash","amount":-4.5}],"total":-4.5,"is_training":false,"rounding":null,"lang":"fr","operator":"Test","unpaid":false,"original":{"fdm_ref":{"fdmId":"MCK00000001","fdmDateTime":"2026-12-26T02:14:34Z","eventLabel":"N","eventCounter":2,"totalCounter":4},"short_signature":"f5afd28f4d82195ddab1ca1356a73599542524c2"}},"webshop_order_id":null,"gift_vouchers_cancelled":[]}','12345678958','signed',0,NULL,6,'2026-12-26T02:14:34.807Z','2026-12-26T02:14:34.812Z',0,NULL);
INSERT INTO "pending_signs" VALUES(6,'P',1,1,'signOrder',0,'{"query":"mutation($data: OrderInput!, $isTraining: Boolean!) { signOrder(data: $data, isTraining: $isTraining) { posId posFiscalTicketNo posDateTime terminalId deviceId eventOperation fdmRef { fdmId fdmDateTime eventLabel eventCounter totalCounter } fdmSwVersion digitalSignature shortSignature verificationUrl vatCalc { label rate taxableAmount vatAmount totalAmount outOfScope } bufferCapacityUsed warnings { message extensions { category code showPos } } informations { message extensions { category code showPos } } footer } }","variables":{"data":{"bookingDate":"2026-12-25","bookingPeriodId":"610ef7ee-0409-43bb-a083-ad190c84f4fc","costCenter":{"id":"T05","reference":"O5","type":"TABLE"},"deviceId":"00:1b:44:11:3a:b7","employeeId":"12345678958","estNo":"2123456791","language":"FR","posDateTime":"2026-12-26T03:14:34.815+01:00","posFiscalTicketNo":1,"posId":"CFOD0061234567","posSwVersion":"pili-pos/1.0.0","terminalId":"POS1","ticketMedium":"NONE","transaction":{"transactionLines":[{"lineTotal":36.0,"lineType":"SINGLE_PRODUCT","mainProduct":{"departmentId":"1","departmentName":"1","productId":"1","productName":"Maki saumon","quantity":3.0,"quantityType":"PIECE","unitPrice":12.0,"vats":[{"label":"B","price":36.0}]}}],"transactionTotal":36.0},"vatNo":"BE0499999960"},"isTraining":false}}','[{"order_id":5,"user_insz":"12345678958","request_json":"{\"language\":\"FR\",\"vatNo\":\"BE0499999960\",\"estNo\":\"2123456791\",\"posId\":\"CFOD0061234567\",\"posFiscalTicketNo\":1,\"posDateTime\":\"2026-12-26T03:14:34.815+01:00\",\"posSwVersion\":\"pili-pos/1.0.0\",\"terminalId\":\"POS1\",\"deviceId\":\"00:1b:44:11:3a:b7\",\"bookingPeriodId\":\"610ef7ee-0409-43bb-a083-ad190c84f4fc\",\"bookingDate\":\"2026-12-25\",\"ticketMedium\":\"NONE\",\"employeeId\":\"12345678958\",\"costCenter\":{\"id\":\"T05\",\"type\":\"TABLE\",\"reference\":\"O5\"},\"transaction\":{\"transactionLines\":[{\"lineType\":\"SINGLE_PRODUCT\",\"mainProduct\":{\"productId\":\"1\",\"productName\":\"Maki saumon\",\"departmentId\":\"1\",\"departmentName\":\"1\",\"quantity\":3.0,\"quantityType\":\"PIECE\",\"unitPrice\":12.0,\"vats\":[{\"label\":\"B\",\"price\":36.0}]},\"lineTotal\":36.0}],\"transactionTotal\":36.0}}","sent_entries":[5,7]}]','table_order','5',5,'{"type":"table_order","bar_slip":{"operator_insz":"12345678958","table_number":5}}','12345678958','signed',0,NULL,7,'2026-12-26T02:14:34.816Z','2026-12-26T02:14:34.819Z',0,NULL);
INSERT INTO "pending_signs" VALUES(7,'N',5,1,'signSale',0,'{"query":"mutation($data: SaleInput!, $isTraining: Boolean!) { signSale(data: $data, isTraining: $isTraining) { posId posFiscalTicketNo posDateTime terminalId deviceId eventOperation fdmRef { fdmId fdmDateTime eventLabel eventCounter totalCounter } fdmSwVersion digitalSignature shortSignature verificationUrl vatCalc { label rate taxableAmount vatAmount totalAmount outOfScope } bufferCapacityUsed warnings { message extensions { category code showPos } } informations { message extensions { category code showPos } } footer } }","variables":{"data":{"bookingDate":"2026-12-25","bookingPeriodId":"610ef7ee-0409-43bb-a083-ad190c84f4fc","costCenter":{"id":"T06","reference":"O6","type":"TABLE"},"deviceId":"00:1b:44:11:3a:b7","employeeId":"12345678958","estNo":"2123456791","financials":[{"amount":18.0,"amountType":"PAYMENT","id":"2","inputMethod":"MANUAL","name":"Card","type":"CARD_DEBIT"}],"language":"FR","posDateTime":"2026-12-26T03:14:34.824+01:00","posFiscalTicketNo":5,"posId":"CFOD0061234567","posSwVersion":"pili-pos/1.0.0","terminalId":"POS1","ticketMedium":"PAPER","transaction":{"transactionLines":[{"lineTotal":18.0,"lineType":"SINGLE_PRODUCT","mainProduct":{"departmentId":"1","departmentName":"1","productId":"2","productName":"Biere","quantity":4.0,"quantityType":"PIECE","unitPrice":4.5,"vats":[{"label":"A","price":18.0}]}}],"transactionTotal":18.0},"vatNo":"BE0499999960"},"isTraining":false}}','[{"order_id":6,"user_insz":"12345678958","request_json":"{\"language\":\"FR\",\"vatNo\":\"BE0499999960\",\"estNo\":\"2123456791\",\"posId\":\"CFOD0061234567\",\"posFiscalTicketNo\":5,\"posDateTime\":\"2026-12-26T03:14:34.824+01:00\",\"posSwVersion\":\"pili-pos/1.0.0\",\"terminalId\":\"POS1\",\"deviceId\":\"00:1b:44:11:3a:b7\",\"bookingPeriodId\":\"610ef7ee-0409-43bb-a083-ad190c84f4fc\",\"bookingDate\":\"2026-12-25\",\"ticketMedium\":\"PAPER\",\"employeeId\":\"12345678958\",\"costCenter\":{\"id\":\"T06\",\"type\":\"TABLE\",\"reference\":\"O6\"},\"transaction\":{\"transactionLines\":[{\"lineType\":\"SINGLE_PRODUCT\",\"mainProduct\":{\"productId\":\"2\",\"productName\":\"Biere\",\"departmentId\":\"1\",\"departmentName\":\"1\",\"quantity\":4.0,\"quantityType\":\"PIECE\",\"unitPrice\":4.5,\"vats\":[{\"label\":\"A\",\"price\":18.0}]},\"lineTotal\":18.0}],\"transactionTotal\":18.0},\"financials\":[{\"id\":\"2\",\"name\":\"Card\",\"type\":\"CARD_DEBIT\",\"inputMethod\":\"MANUAL\",\"amount\":18.0,\"amountType\":\"PAYMENT\"}]}","sent_entries":[6,8]}]','sale','6',6,'{"type":"sale","order_id":6,"training":false,"payments":[{"method":"card","amount_cents":1800}],"cash":false,"delivery":{"medium":"PAPER","email":null},"ticket":{"restaurant_name":"Restaurant Exemple","restaurant_address":"Rue de l''Exemple 1, 4000 Liège","restaurant_vat":"BE0499999960","restaurant_est_no":"2123456791","restaurant_legal_name":"Restaurant Exemple","lines":[{"quantity":4.0,"description":"Bière","unit_price":4.5,"total":18.0,"vat_code":"A"}],"payments":[{"method":"Card","amount":18.0}],"total":18.0,"is_training":false,"rounding":null,"lang":"fr","operator":"Test","unpaid":false,"original":null},"bar_slip":{"operator_insz":"12345678958","table_number":6},"webshop_order_id":null,"eft_payment_ids":[],"gift_vouchers_issued":[],"gift_voucher_redemptions":[]}','12345678958','open',1,'HTTP error: error sending request for url (http://127.0.0.1:44093/graphql)',NULL,'2026-12-26T02:14:34.825Z',NULL,0,NULL);
CREATE TABLE peppol_deliveries (
    id INTEGER PRIMARY KEY,
    fiscal_event_id INTEGER REFERENCES fiscal_events(id),
    invoice_no TEXT NOT NULL,
    customer_endpoint_id TEXT NOT NULL,
    ap_vendor TEXT NOT NULL,
    ap_message_id TEXT,
    ubl_xml TEXT NOT NULL,
    ap_response_json TEXT,
    status TEXT NOT NULL CHECK(status IN ('queued','accepted','failed')) DEFAULT 'queued',
    error_msg TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    accepted_at TEXT
, attempts INTEGER NOT NULL DEFAULT 0, next_attempt_at TEXT, last_attempt_at TEXT, parked_at TEXT, lookup_status TEXT NOT NULL DEFAULT 'unknown'
    CHECK(lookup_status IN ('unknown','registered','not_registered')));
CREATE TABLE peppol_delivery_log (
    id INTEGER PRIMARY KEY,
    delivery_id INTEGER NOT NULL REFERENCES peppol_deliveries(id),
    attempt INTEGER NOT NULL,
    outcome TEXT NOT NULL,
    http_status INTEGER,
    detail TEXT,
    at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE pili_api_failed_orders (
    id INTEGER PRIMARY KEY,
    external_id TEXT,
    seq INTEGER,
    error TEXT NOT NULL,
    raw_json TEXT NOT NULL,
    failed_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE pili_api_sync (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    order_seq INTEGER NOT NULL DEFAULT 0,
    last_ok_at TEXT,
    last_error TEXT,
    auth_error_at TEXT,
    catalog_exported_at TEXT,
    catalog_version TEXT,
    catalog_export_error TEXT
);
INSERT INTO "pili_api_sync" VALUES(1,0,NULL,NULL,NULL,NULL,NULL,NULL);
CREATE TABLE scale_check_log (
    id INTEGER PRIMARY KEY,
    event TEXT NOT NULL CHECK (event IN ('requested','answered','passed','refused','no_values')),
    detail TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE scale_weighings (
    id INTEGER PRIMARY KEY,
    -- No foreign key: a removed line goes, its weighing stays.
    line_id INTEGER NOT NULL,
    order_id INTEGER NOT NULL REFERENCES orders(id),
    weight_grams INTEGER NOT NULL CHECK (weight_grams > 0),
    unit_price_cents INTEGER NOT NULL,
    amount_cents INTEGER NOT NULL,
    tare_grams INTEGER,
    operator_insz TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE sold_out_log (
    id INTEGER PRIMARY KEY,
    menu_item_id INTEGER NOT NULL REFERENCES menu_items(id),
    action TEXT NOT NULL CHECK(action IN ('set','clear','expired')),
    until TEXT,
    by TEXT,
    at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE staff_badges (
    id INTEGER PRIMARY KEY,
    badge_hash TEXT NOT NULL CHECK (length(badge_hash) = 64),
    user_insz TEXT NOT NULL REFERENCES users(insz),
    linked_at TEXT NOT NULL DEFAULT (datetime('now')),
    linked_by TEXT NOT NULL,
    revoked_at TEXT,
    -- NULL with the reason key_changed (the engine revoked it).
    revoked_by TEXT,
    revoke_reason TEXT CHECK (revoke_reason IS NULL OR revoke_reason IN ('manager', 'deactivated', 'key_changed'))
);
CREATE TABLE staff_shifts (
    id INTEGER PRIMARY KEY,
    user_insz TEXT NOT NULL,
    started_at TEXT NOT NULL,
    ended_at TEXT
, started_by TEXT, ended_by TEXT);
CREATE TABLE table_plan (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    -- The table numbers as ranges, canonical form ("1-12, 20-25").
    plan TEXT NOT NULL,
    -- The plan pos.json gave at the last start-up.
    config_plan TEXT NOT NULL,
    changed_at TEXT NOT NULL,
    -- INSZ of the manager, NULL for a pos.json change.
    changed_by TEXT
, zone_names TEXT NOT NULL DEFAULT '');
INSERT INTO "table_plan" VALUES(1,'1-20','1-20','2026-12-26 02:14:34',NULL,'');
CREATE TABLE table_plan_log (
    id INTEGER PRIMARY KEY,
    plan TEXT NOT NULL,
    source TEXT NOT NULL CHECK(source IN ('config', 'admin')),
    changed_by TEXT,
    changed_at TEXT NOT NULL DEFAULT (datetime('now'))
, zone_names TEXT NOT NULL DEFAULT '');
INSERT INTO "table_plan_log" VALUES(1,'1-20','config',NULL,'2026-12-26 02:14:34','');
CREATE TABLE takeaway_tags (
    order_id INTEGER PRIMARY KEY REFERENCES orders(id),
    day TEXT NOT NULL,
    number INTEGER NOT NULL CHECK(number BETWEEN 1 AND 9999),
    customer_name TEXT CHECK(customer_name IS NULL OR length(customer_name) <= 60),
    customer_phone TEXT CHECK(customer_phone IS NULL OR length(customer_phone) <= 30),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    contact_cleared_at TEXT
, pay_on_collection INTEGER NOT NULL DEFAULT 0
    CHECK (pay_on_collection IN (0, 1)), pickup_time TEXT
    CHECK (pickup_time IS NULL OR length(pickup_time) = 5));
INSERT INTO "takeaway_tags" VALUES(1,'2026-12-25',61,NULL,NULL,'2026-12-26T02:14:34.700Z',NULL,0,NULL);
INSERT INTO "takeaway_tags" VALUES(2,'2026-12-25',62,NULL,NULL,'2026-12-26T02:14:34.782Z',NULL,0,NULL);
CREATE TABLE ticket_deliveries (
    id INTEGER PRIMARY KEY,
    fiscal_event_id INTEGER NOT NULL REFERENCES fiscal_events(id),
    medium TEXT NOT NULL CHECK(medium IN ('DIGITAL','PAPER_DIGITAL')),
    recipient TEXT,
    recipient_hint TEXT NOT NULL,
    ticket_text TEXT NOT NULL,
    verification_url TEXT,
    status TEXT NOT NULL
        CHECK(status IN ('pending','sending','sent','failed','fallback_printed','purged'))
        DEFAULT 'pending',
    attempts INTEGER NOT NULL DEFAULT 0,
    next_attempt_at TEXT,
    provider_message_id TEXT,
    last_error TEXT,
    fallback_printed INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE TABLE till_discounts (
    id INTEGER PRIMARY KEY,
    order_id INTEGER NOT NULL REFERENCES orders(id),
    -- NULL for an order discount.
    line_id INTEGER,
    action TEXT NOT NULL CHECK (action IN ('apply','remove')),
    -- NULL on a removal.
    kind TEXT CHECK (kind IS NULL OR kind IN ('percent','amount','free')),
    -- The percent or the amount in cents; NULL on a removal and for
    -- a free order or line.
    value INTEGER,
    -- The change in cents, negative (the sum removed again on a removal
    -- is positive).
    amount_cents INTEGER NOT NULL,
    change_id TEXT NOT NULL,
    grouping_id INTEGER NOT NULL CHECK (grouping_id > 0),
    reason_code TEXT NOT NULL,
    reason_text TEXT,
    manager_insz TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')), pin_reused INTEGER NOT NULL DEFAULT 0
    CHECK (pin_reused IN (0, 1)),
    CHECK (action = 'apply' OR kind IS NULL)
);
CREATE TABLE translations (
    id INTEGER PRIMARY KEY,
    entity_type TEXT NOT NULL,
    entity_id INTEGER NOT NULL,
    field TEXT NOT NULL,
    lang TEXT NOT NULL REFERENCES languages(code),
    value TEXT NOT NULL,
    UNIQUE(entity_type, entity_id, field, lang)
);
INSERT INTO "translations" VALUES(1,'category',990000,'name','fr','Systeme');
INSERT INTO "translations" VALUES(2,'category',990000,'name','en','System');
INSERT INTO "translations" VALUES(3,'category',990000,'name','nl','Systeem');
INSERT INTO "translations" VALUES(4,'category',990000,'name','zh','系统');
INSERT INTO "translations" VALUES(5,'menu_item',990001,'name','fr','Bon cadeau');
INSERT INTO "translations" VALUES(6,'menu_item',990001,'name','en','Gift voucher');
INSERT INTO "translations" VALUES(7,'menu_item',990001,'name','nl','Cadeaubon');
INSERT INTO "translations" VALUES(8,'menu_item',990001,'name','zh','礼品券');
INSERT INTO "translations" VALUES(9,'menu_item',1,'name','fr','Maki saumon');
INSERT INTO "translations" VALUES(10,'menu_item',2,'name','fr','Bière');
CREATE TABLE users (
    insz TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    role TEXT NOT NULL CHECK(role IN ('admin','cashier','waiter')),
    pin_hash TEXT,
    active INTEGER NOT NULL DEFAULT 1
, presence_only INTEGER NOT NULL DEFAULT 0
    CHECK (presence_only IN (0, 1)));
INSERT INTO "users" VALUES('12345678958','Test','admin',NULL,1,0);
CREATE TABLE webshop_orders (
    order_id INTEGER PRIMARY KEY REFERENCES orders(id),
    hubrise_order_id TEXT NOT NULL UNIQUE,
    channel TEXT NOT NULL,
    channel_kind TEXT CHECK(channel_kind IN ('platform','webshop')),
    service_type TEXT CHECK(service_type IN ('delivery','collection','eat_in')),
    -- NULL while the payment is unclear.
    payment_mode TEXT CHECK(payment_mode IN ('prepaid','unpaid')),
    payment_type TEXT CHECK(payment_type IN ('APP','ONLINE')),
    fiscal_state TEXT NOT NULL DEFAULT 'pending' CHECK(fiscal_state IN (
        'pending','signing','signed_p','signed_n','voided','rejected',
        'refund_pending','cancel_pending','refunded','closed')),
    resolution TEXT NOT NULL DEFAULT 'needs_review'
        CHECK(resolution IN ('ok','needs_review')),
    -- JSON: why the order needs review, and softer warnings.
    attention_json TEXT NOT NULL DEFAULT '[]',
    warnings_json TEXT NOT NULL DEFAULT '[]',
    -- JSON: the lines to sign, resolved against the menu.
    lines_json TEXT NOT NULL DEFAULT '[]',
    p_event_id INTEGER REFERENCES fiscal_events(id),
    n_event_id INTEGER REFERENCES fiscal_events(id),
    refund_event_id INTEGER REFERENCES fiscal_events(id),
    accepted_by TEXT,
    accepted_at TEXT,
    resolved_at TEXT NOT NULL DEFAULT (datetime('now'))
, fiscal_reference TEXT);
CREATE TABLE z_reports (
    id INTEGER PRIMARY KEY,
    report_date TEXT NOT NULL,
    sequence_number INTEGER NOT NULL,
    data_json TEXT NOT NULL,
    fiscal_event_id INTEGER REFERENCES fiscal_events(id),
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
INSERT INTO "z_reports" VALUES(1,'2026-12-25',1,'{"language":"FR","vatNo":"BE0499999960","estNo":"2123456791","posId":"CFOD0061234567","posFiscalTicketNo":1,"posDateTime":"2026-12-26T03:14:34.744+01:00","posSwVersion":"pili-pos/1.0.0","terminalId":"POS1","deviceId":"00:1b:44:11:3a:b7","bookingPeriodId":"eb35cd42-9ee7-40d2-a86c-c480170fa579","bookingDate":"2026-12-25","ticketMedium":"PAPER","employeeId":"12345678958","reportNo":1,"reportBookingDate":"2026-12-25","posDevices":[{"posId":"CFOD0061234567","terminalId":"POS1","firstPosDateTime":"2026-12-26T03:14:34.703+01:00","lastPosDateTime":"2026-12-26T03:14:34.703+01:00"}],"fdmDevices":[{"fdmId":"MCK00000001","firstFdmDateTime":"2026-12-26T02:14:34Z","firstTotalCounter":1,"lastFdmDateTime":"2026-12-26T02:14:34Z","lastTotalCounter":1}],"turnover":{"transactions":[{"eventLabel":"N","ticketCount":1,"amount":12.0}],"departments":[{"departmentId":"1","departmentName":"1","amount":12.0}],"vats":[{"label":"B","rate":12.0,"taxableAmount":10.71,"vatAmount":1.29,"totalAmount":12.0}],"payments":[{"id":"1","name":"Cash","type":"CASH","amount":[{"type":"PAYMENT","normalAmount":12.0,"negativeCorrections":0.0,"positiveCorrections":0.0,"correctionsCount":0,"totalAmount":12.0}]}],"drawersOpenCount":0,"negQuantities":[],"priceChanges":[],"invoices":[]}}',2,'2026-12-26 02:14:34');
CREATE INDEX idx_translations_lookup
    ON translations(entity_type, entity_id, lang);
CREATE INDEX idx_hubrise_events_pending
    ON hubrise_events(received_at)
    WHERE processed_at IS NULL;
CREATE UNIQUE INDEX idx_orders_hubrise_order_id
    ON orders(hubrise_order_id)
    WHERE hubrise_order_id IS NOT NULL;
CREATE INDEX idx_hubrise_outbox_pending
    ON hubrise_outbox(created_at) WHERE sent_at IS NULL;
CREATE INDEX idx_peppol_deliveries_invoice
    ON peppol_deliveries(invoice_no);
CREATE INDEX idx_order_entries_order ON order_entries(order_id, id);
CREATE TRIGGER order_entries_no_delete
BEFORE DELETE ON order_entries
BEGIN
    SELECT RAISE(ABORT, 'order entries are append-only');
END;
CREATE TRIGGER order_entries_no_rewrite
BEFORE UPDATE OF order_id, line_id, menu_item_id, quantity, unit_price_cents,
                 vat_code, name, department_id, department_name, kind, created_at
ON order_entries
BEGIN
    SELECT RAISE(ABORT, 'order entries are append-only');
END;
CREATE UNIQUE INDEX idx_booking_periods_one_open
    ON booking_periods ((closed_at IS NULL)) WHERE closed_at IS NULL;
CREATE TRIGGER booking_periods_no_reopen
BEFORE UPDATE ON booking_periods
WHEN OLD.closed_at IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'booking period is closed');
END;
CREATE TRIGGER booking_periods_no_delete
BEFORE DELETE ON booking_periods
BEGIN
    SELECT RAISE(ABORT, 'booking periods cannot be deleted');
END;
CREATE TRIGGER fiscal_events_no_delete
BEFORE DELETE ON fiscal_events
BEGIN
    SELECT RAISE(ABORT, 'fiscal events are append-only');
END;
CREATE TRIGGER fiscal_events_no_rewrite
BEFORE UPDATE ON fiscal_events
BEGIN
    SELECT RAISE(ABORT, 'fiscal events are append-only');
END;
CREATE TRIGGER z_reports_no_delete
BEFORE DELETE ON z_reports
BEGIN
    SELECT RAISE(ABORT, 'z-reports are append-only');
END;
CREATE TRIGGER z_reports_no_rewrite
BEFORE UPDATE ON z_reports
BEGIN
    SELECT RAISE(ABORT, 'z-reports are append-only');
END;
CREATE INDEX idx_ticket_deliveries_due
    ON ticket_deliveries(status, next_attempt_at);
CREATE TRIGGER ticket_deliveries_no_delete
BEFORE DELETE ON ticket_deliveries
BEGIN
    SELECT RAISE(ABORT, 'ticket deliveries are append-only, never delete');
END;
CREATE TRIGGER ticket_deliveries_no_rewrite
BEFORE UPDATE OF fiscal_event_id, ticket_text, medium
ON ticket_deliveries
BEGIN
    SELECT RAISE(ABORT, 'ticket deliveries: fiscal_event_id/ticket_text/medium are immutable');
END;
CREATE TRIGGER original_prints_no_delete
BEFORE DELETE ON original_prints
BEGIN
    SELECT RAISE(ABORT, 'original prints are append-only, never delete');
END;
CREATE TRIGGER original_prints_no_update
BEFORE UPDATE ON original_prints
BEGIN
    SELECT RAISE(ABORT, 'original prints are append-only, never update');
END;
CREATE INDEX idx_staff_shifts_open ON staff_shifts(user_insz, ended_at);
CREATE UNIQUE INDEX idx_pending_signs_one_open
    ON pending_signs ((status)) WHERE status = 'open';
CREATE INDEX idx_pending_signs_order ON pending_signs(order_id, status);
CREATE TRIGGER pending_signs_request_immutable
BEFORE UPDATE OF event_label, first_ticket_no, ticket_count, mutation, is_training,
    request_body, archive_json, kind, subject, order_id, user_insz, created_at
ON pending_signs
BEGIN
    SELECT RAISE(ABORT, 'a pending sign request is immutable');
END;
CREATE TRIGGER pending_signs_context_on_resolution
BEFORE UPDATE OF context_json ON pending_signs
WHEN NEW.status = 'open'
BEGIN
    SELECT RAISE(ABORT, 'a pending sign context changes only on resolution');
END;
CREATE TRIGGER pending_signs_no_reopen
BEFORE UPDATE OF status, attempts, last_error, fiscal_event_id, resolved_at ON pending_signs
WHEN OLD.status <> 'open'
BEGIN
    SELECT RAISE(ABORT, 'a resolved sign request cannot change');
END;
CREATE TRIGGER pending_signs_no_delete
BEFORE DELETE ON pending_signs
BEGIN
    SELECT RAISE(ABORT, 'pending sign requests cannot be deleted');
END;
CREATE TRIGGER fiscal_events_period_open
BEFORE INSERT ON fiscal_events
WHEN EXISTS (
    SELECT 1 FROM booking_periods
    WHERE id = json_extract(NEW.event_data_json, '$.bookingPeriodId')
      AND closed_at IS NOT NULL
)
BEGIN
    SELECT RAISE(ABORT, 'booking period is closed');
END;
CREATE TRIGGER table_plan_log_no_update
BEFORE UPDATE ON table_plan_log
BEGIN
    SELECT RAISE(ABORT, 'table_plan_log is append-only');
END;
CREATE TRIGGER table_plan_log_no_delete
BEFORE DELETE ON table_plan_log
BEGIN
    SELECT RAISE(ABORT, 'table_plan_log is append-only');
END;
CREATE UNIQUE INDEX idx_hubrise_outbox_private_ref
    ON hubrise_outbox(private_ref) WHERE private_ref IS NOT NULL;
CREATE INDEX idx_hubrise_outbox_order
    ON hubrise_outbox(hubrise_order_id, id) WHERE sent_at IS NULL;
CREATE INDEX idx_webshop_orders_state
    ON webshop_orders(fiscal_state, resolution);
CREATE INDEX idx_order_price_changes_order
    ON order_price_changes(order_id, entry_id);
CREATE TRIGGER order_price_changes_no_delete
BEFORE DELETE ON order_price_changes
BEGIN
    SELECT RAISE(ABORT, 'order price changes are append-only');
END;
CREATE TRIGGER order_price_changes_no_update
BEFORE UPDATE ON order_price_changes
BEGIN
    SELECT RAISE(ABORT, 'order price changes are append-only');
END;
CREATE TRIGGER integration_switch_log_no_update
BEFORE UPDATE ON integration_switch_log
BEGIN
    SELECT RAISE(ABORT, 'integration_switch_log is append-only');
END;
CREATE TRIGGER integration_switch_log_no_delete
BEFORE DELETE ON integration_switch_log
BEGIN
    SELECT RAISE(ABORT, 'integration_switch_log is append-only');
END;
CREATE INDEX idx_eft_payments_order ON eft_payments(order_id);
CREATE INDEX idx_eft_payments_open
    ON eft_payments(status) WHERE status IN ('sent','unknown');
CREATE TRIGGER eft_payments_no_delete
BEFORE DELETE ON eft_payments
BEGIN
    SELECT RAISE(ABORT, 'eft_payments rows are never deleted');
END;
CREATE TRIGGER eft_payments_starts_sent
BEFORE INSERT ON eft_payments
WHEN NEW.status <> 'sent' OR NEW.used_event_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'eft_payments rows start as sent and unused');
END;
CREATE TRIGGER eft_payments_request_fixed
BEFORE UPDATE ON eft_payments
WHEN NEW.id <> OLD.id
  OR NEW.reference <> OLD.reference
  OR NEW.order_id <> OLD.order_id
  OR NEW.terminal_kind <> OLD.terminal_kind
  OR NEW.amount_cents <> OLD.amount_cents
  OR NEW.user_insz <> OLD.user_insz
  OR NEW.created_at <> OLD.created_at
BEGIN
    SELECT RAISE(ABORT, 'eft_payments: the request of a payment never changes');
END;
CREATE TRIGGER eft_payments_status_moves
BEFORE UPDATE OF status ON eft_payments
WHEN NEW.status <> OLD.status
  AND (OLD.status NOT IN ('sent','unknown') OR NEW.status = 'sent')
BEGIN
    SELECT RAISE(ABORT, 'eft_payments: this status change is not allowed');
END;
CREATE TRIGGER eft_payments_answer_final
BEFORE UPDATE ON eft_payments
WHEN OLD.status IN ('approved','declined','cancelled','not_sent')
  AND (NEW.status <> OLD.status
    OR NEW.card_type IS NOT OLD.card_type
    OR NEW.brand IS NOT OLD.brand
    OR NEW.terminal_reference IS NOT OLD.terminal_reference
    OR NEW.authorisation_code IS NOT OLD.authorisation_code
    OR NEW.masked_pan IS NOT OLD.masked_pan
    OR NEW.customer_receipt IS NOT OLD.customer_receipt
    OR NEW.detail IS NOT OLD.detail
    OR NEW.resolved_at IS NOT OLD.resolved_at)
BEGIN
    SELECT RAISE(ABORT, 'eft_payments: a final answer never changes');
END;
CREATE TRIGGER eft_payments_used_once
BEFORE UPDATE OF used_event_id ON eft_payments
WHEN NEW.used_event_id IS NOT OLD.used_event_id
  AND (OLD.used_event_id IS NOT NULL OR OLD.status <> 'approved')
BEGIN
    SELECT RAISE(ABORT, 'eft_payments: only an approved payment is used, once');
END;
CREATE TRIGGER order_entries_till_op_fixed
BEFORE UPDATE OF till_op ON order_entries
BEGIN
    SELECT RAISE(ABORT, 'order entries are append-only');
END;
CREATE INDEX idx_till_discounts_order ON till_discounts(order_id, id);
CREATE TRIGGER till_discounts_no_delete
BEFORE DELETE ON till_discounts
BEGIN
    SELECT RAISE(ABORT, 'till discounts are append-only');
END;
CREATE TRIGGER till_discounts_no_update
BEFORE UPDATE ON till_discounts
BEGIN
    SELECT RAISE(ABORT, 'till discounts are append-only');
END;
CREATE TRIGGER invoices_no_update
BEFORE UPDATE ON invoices
BEGIN
    SELECT RAISE(ABORT, 'invoices is append-only');
END;
CREATE TRIGGER invoices_no_delete
BEFORE DELETE ON invoices
BEGIN
    SELECT RAISE(ABORT, 'invoices is append-only');
END;
CREATE TRIGGER invoice_sales_no_update
BEFORE UPDATE ON invoice_sales
BEGIN
    SELECT RAISE(ABORT, 'invoice_sales is append-only');
END;
CREATE TRIGGER invoice_sales_no_delete
BEFORE DELETE ON invoice_sales
BEGIN
    SELECT RAISE(ABORT, 'invoice_sales is append-only');
END;
CREATE INDEX idx_peppol_deliveries_queue
    ON peppol_deliveries(next_attempt_at) WHERE status = 'queued';
CREATE INDEX idx_peppol_delivery_log_delivery
    ON peppol_delivery_log(delivery_id);
CREATE TRIGGER peppol_delivery_log_no_update
BEFORE UPDATE ON peppol_delivery_log
BEGIN
    SELECT RAISE(ABORT, 'peppol_delivery_log is append-only');
END;
CREATE TRIGGER peppol_delivery_log_no_delete
BEFORE DELETE ON peppol_delivery_log
BEGIN
    SELECT RAISE(ABORT, 'peppol_delivery_log is append-only');
END;
CREATE VIEW v_invoice_journal AS
SELECT
    i.invoice_no AS invoice_no,
    i.issue_date AS issue_date,
    json_extract(i.customer_json, '$.vat_number') AS customer_vat_number,
    json_extract(i.customer_json, '$.name') AS customer_name,
    json_extract(i.vat_json, '$.A.base') AS base_a_cents,
    json_extract(i.vat_json, '$.A.vat') AS vat_a_cents,
    json_extract(i.vat_json, '$.B.base') AS base_b_cents,
    json_extract(i.vat_json, '$.B.vat') AS vat_b_cents,
    json_extract(i.vat_json, '$.C.base') AS base_c_cents,
    json_extract(i.vat_json, '$.C.vat') AS vat_c_cents,
    json_extract(i.vat_json, '$.D.base') AS base_d_cents,
    json_extract(i.vat_json, '$.X.base') AS base_x_cents,
    i.total_cents AS total_cents,
    f.fdm_id AS fdm_id,
    f.event_label AS event_label,
    f.fdm_datetime AS fdm_datetime,
    f.sequence_number AS event_sequence,
    (SELECT p.status FROM peppol_deliveries p
      WHERE p.fiscal_event_id = i.fiscal_event_id
      ORDER BY p.id DESC LIMIT 1) AS peppol_status
FROM invoices i
JOIN fiscal_events f ON f.id = i.fiscal_event_id
ORDER BY i.invoice_seq;
CREATE INDEX idx_sold_out_log_item ON sold_out_log(menu_item_id);
CREATE TRIGGER sold_out_log_no_update
BEFORE UPDATE ON sold_out_log
BEGIN
    SELECT RAISE(ABORT, 'sold_out_log is append-only');
END;
CREATE TRIGGER sold_out_log_no_delete
BEFORE DELETE ON sold_out_log
BEGIN
    SELECT RAISE(ABORT, 'sold_out_log is append-only');
END;
CREATE INDEX idx_hubrise_inventory_sync_dirty
    ON hubrise_inventory_sync(dirty) WHERE dirty = 1;
CREATE INDEX idx_menu_change_log_entity
    ON menu_change_log(entity_type, entity_id);
CREATE TRIGGER menu_change_log_no_update
BEFORE UPDATE ON menu_change_log
BEGIN
    SELECT RAISE(ABORT, 'menu_change_log is append-only');
END;
CREATE TRIGGER menu_change_log_no_delete
BEFORE DELETE ON menu_change_log
BEGIN
    SELECT RAISE(ABORT, 'menu_change_log is append-only');
END;
CREATE TRIGGER owner_settings_log_no_update
BEFORE UPDATE ON owner_settings_log
BEGIN
    SELECT RAISE(ABORT, 'owner_settings_log is append-only');
END;
CREATE TRIGGER owner_settings_log_no_delete
BEFORE DELETE ON owner_settings_log
BEGIN
    SELECT RAISE(ABORT, 'owner_settings_log is append-only');
END;
CREATE INDEX idx_allergen_change_log_entity
    ON allergen_change_log(entity_type, entity_id, id);
CREATE TRIGGER allergen_change_log_no_update
BEFORE UPDATE ON allergen_change_log
BEGIN
    SELECT RAISE(ABORT, 'allergen_change_log is append-only');
END;
CREATE TRIGGER allergen_change_log_no_delete
BEFORE DELETE ON allergen_change_log
BEGIN
    SELECT RAISE(ABORT, 'allergen_change_log is append-only');
END;
CREATE INDEX idx_order_line_courses_order ON order_line_courses(order_id);
CREATE TRIGGER gift_vouchers_no_update
BEFORE UPDATE ON gift_vouchers
BEGIN
    SELECT RAISE(ABORT, 'gift_vouchers is append-only');
END;
CREATE TRIGGER gift_vouchers_no_delete
BEFORE DELETE ON gift_vouchers
BEGIN
    SELECT RAISE(ABORT, 'gift_vouchers is append-only');
END;
CREATE INDEX idx_gift_voucher_movements_voucher
    ON gift_voucher_movements(voucher_id, id);
CREATE TRIGGER gift_voucher_movements_no_update
BEFORE UPDATE ON gift_voucher_movements
BEGIN
    SELECT RAISE(ABORT, 'gift_voucher_movements is append-only');
END;
CREATE TRIGGER gift_voucher_movements_no_delete
BEFORE DELETE ON gift_voucher_movements
BEGIN
    SELECT RAISE(ABORT, 'gift_voucher_movements is append-only');
END;
CREATE TRIGGER gift_voucher_prints_no_update
BEFORE UPDATE ON gift_voucher_prints
BEGIN
    SELECT RAISE(ABORT, 'gift_voucher_prints is append-only');
END;
CREATE TRIGGER gift_voucher_prints_no_delete
BEFORE DELETE ON gift_voucher_prints
BEGIN
    SELECT RAISE(ABORT, 'gift_voucher_prints is append-only');
END;
CREATE UNIQUE INDEX staff_badges_active_badge
    ON staff_badges(badge_hash) WHERE revoked_at IS NULL;
CREATE UNIQUE INDEX staff_badges_active_user
    ON staff_badges(user_insz) WHERE revoked_at IS NULL;
CREATE TRIGGER staff_badges_no_delete
BEFORE DELETE ON staff_badges
BEGIN
    SELECT RAISE(ABORT, 'staff_badges rows are never deleted');
END;
CREATE TRIGGER staff_badges_revoke_only
BEFORE UPDATE ON staff_badges
WHEN OLD.revoked_at IS NOT NULL OR NEW.revoked_at IS NULL OR NEW.revoke_reason IS NULL
  OR NEW.badge_hash IS NOT OLD.badge_hash OR NEW.user_insz IS NOT OLD.user_insz
  OR NEW.linked_at IS NOT OLD.linked_at OR NEW.linked_by IS NOT OLD.linked_by
BEGIN
    SELECT RAISE(ABORT, 'staff_badges: only one revocation may change a row');
END;
CREATE TRIGGER badge_log_no_update
BEFORE UPDATE ON badge_log
BEGIN
    SELECT RAISE(ABORT, 'badge_log is append-only');
END;
CREATE TRIGGER badge_log_no_delete
BEFORE DELETE ON badge_log
BEGIN
    SELECT RAISE(ABORT, 'badge_log is append-only');
END;
CREATE TRIGGER badge_scans_no_update
BEFORE UPDATE ON badge_scans
BEGIN
    SELECT RAISE(ABORT, 'badge_scans is append-only');
END;
CREATE TRIGGER badge_scans_no_delete
BEFORE DELETE ON badge_scans
BEGIN
    SELECT RAISE(ABORT, 'badge_scans is append-only');
END;
CREATE TRIGGER order_entries_weight_fixed
BEFORE UPDATE OF weight_grams, weighed_amount_cents ON order_entries
BEGIN
    SELECT RAISE(ABORT, 'order entries are append-only');
END;
CREATE INDEX idx_scale_weighings_line ON scale_weighings(line_id);
CREATE TRIGGER scale_weighings_no_delete
BEFORE DELETE ON scale_weighings
BEGIN
    SELECT RAISE(ABORT, 'scale weighings are append-only');
END;
CREATE TRIGGER scale_weighings_no_update
BEFORE UPDATE ON scale_weighings
BEGIN
    SELECT RAISE(ABORT, 'scale weighings are append-only');
END;
CREATE TRIGGER scale_check_log_no_delete
BEFORE DELETE ON scale_check_log
BEGIN
    SELECT RAISE(ABORT, 'scale check log is append-only');
END;
CREATE TRIGGER scale_check_log_no_update
BEFORE UPDATE ON scale_check_log
BEGIN
    SELECT RAISE(ABORT, 'scale check log is append-only');
END;
CREATE INDEX idx_owner_alert_log_kind ON owner_alert_log(kind, id);
CREATE TRIGGER owner_alert_log_no_update
BEFORE UPDATE ON owner_alert_log
BEGIN
    SELECT RAISE(ABORT, 'owner_alert_log is append-only');
END;
CREATE TRIGGER owner_alert_log_no_delete
BEFORE DELETE ON owner_alert_log
BEGIN
    SELECT RAISE(ABORT, 'owner_alert_log is append-only');
END;
CREATE INDEX idx_bowl_option_lines_bowl ON bowl_option_lines(bowl_line_id);
CREATE UNIQUE INDEX idx_takeaway_tags_day_number
    ON takeaway_tags(day, number);
CREATE TRIGGER catalog_changes_no_replace
BEFORE INSERT ON catalog_changes
WHEN EXISTS (SELECT 1 FROM catalog_changes
             WHERE change_id = NEW.change_id OR (NEW.id IS NOT NULL AND id = NEW.id))
BEGIN
    SELECT RAISE(ABORT, 'catalog_changes is append-only');
END;
CREATE INDEX idx_catalog_changes_field
    ON catalog_changes(entity, key, field);
CREATE TRIGGER catalog_changes_no_update
BEFORE UPDATE ON catalog_changes
BEGIN
    SELECT RAISE(ABORT, 'catalog_changes is append-only');
END;
CREATE TRIGGER catalog_changes_no_delete
BEFORE DELETE ON catalog_changes
BEGIN
    SELECT RAISE(ABORT, 'catalog_changes is append-only');
END;
CREATE INDEX idx_catalog_change_state_state
    ON catalog_change_state(state);
CREATE TRIGGER catalog_change_state_starts_pending
BEFORE INSERT ON catalog_change_state
WHEN NEW.state IS NOT 'pending'
    OR EXISTS (SELECT 1 FROM catalog_change_state WHERE change_id = NEW.change_id)
BEGIN
    SELECT RAISE(ABORT, 'a catalog change state starts pending, once');
END;
CREATE TRIGGER catalog_change_state_final
BEFORE UPDATE ON catalog_change_state
WHEN OLD.state <> 'pending' OR NEW.change_id <> OLD.change_id
BEGIN
    SELECT RAISE(ABORT, 'a settled catalog change keeps its state');
END;
CREATE TRIGGER catalog_change_state_no_delete
BEFORE DELETE ON catalog_change_state
BEGIN
    SELECT RAISE(ABORT, 'catalog_change_state is never deleted');
END;
CREATE INDEX idx_catalog_changes_origin ON catalog_changes(origin);
CREATE TRIGGER catalog_publish_requests_no_delete
BEFORE DELETE ON catalog_publish_requests
BEGIN
    SELECT RAISE(ABORT, 'catalog_publish_requests is never deleted');
END;
CREATE INDEX idx_order_lines_order ON order_lines(order_id, id);
CREATE INDEX idx_order_entries_line ON order_entries(line_id);
CREATE INDEX idx_fiscal_events_order ON fiscal_events(order_id);
CREATE INDEX idx_payments_order ON payments(order_id);
CREATE INDEX idx_orders_status ON orders(status);
CREATE INDEX idx_order_price_changes_line ON order_price_changes(line_id);
CREATE INDEX idx_fiscal_events_fdm_total
    ON fiscal_events(fdm_id, json_extract(fdm_response_json, '$.fdmRef.totalCounter'))
    WHERE json_valid(fdm_response_json);
CREATE INDEX idx_fiscal_events_response_total
    ON fiscal_events(json_extract(fdm_response_json, '$.fdmRef.totalCounter'))
    WHERE json_valid(fdm_response_json);
CREATE INDEX idx_fiscal_events_request_ref
    ON fiscal_events(json_extract(event_data_json, '$.fdmRef.totalCounter'))
    WHERE json_valid(event_data_json);
CREATE INDEX idx_fiscal_events_ticket_no
    ON fiscal_events(json_extract(event_data_json, '$.posFiscalTicketNo'))
    WHERE json_valid(event_data_json);
CREATE INDEX idx_fiscal_events_booking_period
    ON fiscal_events(json_extract(event_data_json, '$.bookingPeriodId'))
    WHERE json_valid(event_data_json);
CREATE TRIGGER order_entries_sent_once
BEFORE UPDATE OF sent_event_id ON order_entries
WHEN OLD.sent_event_id IS NOT NULL AND NEW.sent_event_id IS NOT OLD.sent_event_id
BEGIN
    SELECT RAISE(ABORT, 'an order entry is sent once');
END;
CREATE TRIGGER pending_signs_context_frozen
BEFORE UPDATE OF context_json ON pending_signs
WHEN OLD.status <> 'open' AND NEW.context_json IS NOT OLD.context_json
BEGIN
    SELECT RAISE(ABORT, 'a resolved sign request cannot change');
END;
CREATE TRIGGER orders_no_reopen
BEFORE UPDATE OF status ON orders
WHEN OLD.status <> 'open' AND NEW.status IS NOT OLD.status
    AND NOT (OLD.status = 'voided' AND NEW.status = 'closed')
BEGIN
    SELECT RAISE(ABORT, 'a closed or voided order cannot change status');
END;
CREATE TRIGGER order_lines_no_insert_unless_open
BEFORE INSERT ON order_lines
WHEN (SELECT status FROM orders WHERE id = NEW.order_id) <> 'open'
BEGIN
    SELECT RAISE(ABORT, 'the order is not open');
END;
CREATE TRIGGER order_lines_no_delete_unless_open
BEFORE DELETE ON order_lines
WHEN EXISTS (SELECT 1 FROM fiscal_events)
    AND (SELECT status FROM orders WHERE id = OLD.order_id) <> 'open'
BEGIN
    SELECT RAISE(ABORT, 'the order is not open');
END;
CREATE TRIGGER order_lines_no_update_unless_open
BEFORE UPDATE OF order_id, menu_item_id, quantity, unit_price_cents, vat_code, name,
    modifiers_json, department_id, department_name, weight_grams, weighed_amount_cents
ON order_lines
WHEN (SELECT status FROM orders WHERE id = OLD.order_id) <> 'open'
    OR (SELECT status FROM orders WHERE id = NEW.order_id) <> 'open'
BEGIN
    SELECT RAISE(ABORT, 'the order is not open');
END;
CREATE TRIGGER payments_no_update
BEFORE UPDATE ON payments
BEGIN
    SELECT RAISE(ABORT, 'payments are append-only');
END;
CREATE TRIGGER payments_no_delete
BEFORE DELETE ON payments
WHEN EXISTS (SELECT 1 FROM fiscal_events)
BEGIN
    SELECT RAISE(ABORT, 'payments are append-only');
END;
CREATE TRIGGER fiscal_counters_only_increase
BEFORE UPDATE ON fiscal_counters
WHEN EXISTS (SELECT 1 FROM fiscal_events)
    AND (NEW.event_label IS NOT OLD.event_label
        OR (NEW.current_value <= OLD.current_value
            AND NOT (NEW.current_value = 1 AND OLD.current_value >= 999999999)))
BEGIN
    SELECT RAISE(ABORT, 'a fiscal counter only goes up');
END;
CREATE TRIGGER fiscal_counters_no_delete
BEFORE DELETE ON fiscal_counters
WHEN EXISTS (SELECT 1 FROM fiscal_events)
BEGIN
    SELECT RAISE(ABORT, 'a fiscal counter is never deleted');
END;
CREATE TRIGGER gift_voucher_movements_balance
BEFORE INSERT ON gift_voucher_movements
WHEN (NEW.kind = 'issue' AND (NEW.amount_cents <= 0 OR EXISTS (
          SELECT 1 FROM gift_voucher_movements WHERE voucher_id = NEW.voucher_id)))
    OR (NEW.kind IN ('redeem', 'cancel') AND (
          NEW.amount_cents >= 0
          OR NOT EXISTS (SELECT 1 FROM gift_voucher_movements
                         WHERE voucher_id = NEW.voucher_id AND kind = 'issue')
          OR EXISTS (SELECT 1 FROM gift_voucher_movements
                     WHERE voucher_id = NEW.voucher_id AND kind = 'cancel')
          OR (SELECT SUM(amount_cents) FROM gift_voucher_movements
              WHERE voucher_id = NEW.voucher_id) + NEW.amount_cents < 0))
BEGIN
    SELECT RAISE(ABORT, 'gift voucher balance: movement refused');
END;
CREATE TRIGGER z_reports_unique_number
BEFORE INSERT ON z_reports
WHEN EXISTS (SELECT 1 FROM z_reports WHERE sequence_number = NEW.sequence_number)
BEGIN
    SELECT RAISE(ABORT, 'this Z number is taken');
END;
CREATE TRIGGER pending_signs_refusals_no_reopen
BEFORE UPDATE OF refusals, refusal_codes ON pending_signs
WHEN OLD.status <> 'open'
BEGIN
    SELECT RAISE(ABORT, 'a resolved sign request cannot change');
END;
CREATE TRIGGER pending_sign_closures_no_update
BEFORE UPDATE ON pending_sign_closures
BEGIN
    SELECT RAISE(ABORT, 'pending sign closures are append-only');
END;
CREATE TRIGGER pending_sign_closures_no_delete
BEFORE DELETE ON pending_sign_closures
BEGIN
    SELECT RAISE(ABORT, 'pending sign closures are append-only');
END;
CREATE TRIGGER late_sign_answers_claimed_once
BEFORE UPDATE ON late_sign_answers
WHEN OLD.claimed_at IS NOT NULL OR NEW.claimed_at IS NULL
    OR NEW.pending_sign_id <> OLD.pending_sign_id OR NEW.archived_at <> OLD.archived_at
BEGIN
    SELECT RAISE(ABORT, 'a late sign answer is only claimed, once');
END;
CREATE TRIGGER late_sign_answers_no_delete
BEFORE DELETE ON late_sign_answers
BEGIN
    SELECT RAISE(ABORT, 'late sign answers cannot be deleted');
END;
CREATE TRIGGER eft_manual_resolutions_no_update
BEFORE UPDATE ON eft_manual_resolutions
BEGIN
    SELECT RAISE(ABORT, 'eft_manual_resolutions rows never change');
END;
CREATE TRIGGER eft_manual_resolutions_no_delete
BEFORE DELETE ON eft_manual_resolutions
BEGIN
    SELECT RAISE(ABORT, 'eft_manual_resolutions rows are never deleted');
END;
CREATE TRIGGER eft_manual_resolutions_of_unknown
BEFORE INSERT ON eft_manual_resolutions
WHEN (SELECT status FROM eft_payments WHERE id = NEW.payment_id) IS NOT 'unknown'
BEGIN
    SELECT RAISE(ABORT, 'eft_manual_resolutions: only an unknown payment is resolved by hand');
END;
CREATE INDEX idx_bill_splits_parent ON bill_splits(parent_order_id);
CREATE INDEX idx_bill_split_lines_child ON bill_split_lines(child_order_id);
CREATE INDEX idx_bill_split_entries_entry ON bill_split_entries(parent_entry_id);
CREATE TRIGGER bill_splits_settled_once
BEFORE UPDATE ON bill_splits
WHEN OLD.settled_at IS NOT NULL
    OR NEW.child_order_id <> OLD.child_order_id
    OR NEW.parent_order_id <> OLD.parent_order_id
BEGIN
    SELECT RAISE(ABORT, 'a split bill is settled once');
END;
CREATE TRIGGER bill_splits_no_delete
BEFORE DELETE ON bill_splits
BEGIN
    SELECT RAISE(ABORT, 'split bills are append-only');
END;
CREATE TRIGGER bill_split_lines_no_update
BEFORE UPDATE ON bill_split_lines
BEGIN
    SELECT RAISE(ABORT, 'split bills are append-only');
END;
CREATE TRIGGER bill_split_lines_no_delete
BEFORE DELETE ON bill_split_lines
BEGIN
    SELECT RAISE(ABORT, 'split bills are append-only');
END;
CREATE TRIGGER bill_split_entries_no_update
BEFORE UPDATE ON bill_split_entries
BEGIN
    SELECT RAISE(ABORT, 'split bills are append-only');
END;
CREATE TRIGGER bill_split_entries_no_delete
BEFORE DELETE ON bill_split_entries
BEGIN
    SELECT RAISE(ABORT, 'split bills are append-only');
END;
COMMIT;
