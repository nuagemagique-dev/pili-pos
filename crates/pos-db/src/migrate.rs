//! Versioned migration runner.
//!
//! The MVP shipped with a single one-shot `schema::run_migrations`
//! that ran the entire `SCHEMA_SQL` blob via `CREATE TABLE IF NOT
//! EXISTS`. That was fine while we owned every database, but once a
//! kiosk is in production we can no longer assume the DB is empty -
//! we need to know **which** schema migrations have already been
//! applied so we can append new ones safely.
//!
//! Design:
//!
//! - `_migrations_applied` table tracks `(version, name, applied_at)`.
//! - The `MIGRATIONS` array lists every migration in ascending
//!   `version` order. Order is the source of truth - versions must be
//!   strictly increasing.
//! - Each migration runs in its own `IMMEDIATE` transaction; if the
//!   SQL fails the transaction rolls back and the runner returns the
//!   error.
//! - Migration `001` is the original `SCHEMA_SQL` blob. For backwards
//!   compatibility we detect databases that were created by the old
//!   one-shot runner (have `fiscal_events` but no `_migrations_applied`)
//!   and stamp them as version 1 without re-running the SQL.
//!
//! Adding a new migration:
//! 1. Append a `Migration { version: N, name: …, sql: … }` to
//!    `MIGRATIONS` below.
//! 2. Versions must be strictly monotonic - no gaps required, no
//!    re-ordering ever.
//! 3. Tests live in this file; add coverage when introducing a
//!    schema-changing migration.

use rusqlite::Connection;

use crate::schema::{
    MIGRATION_002_CATALOGUE_FISCAL_FIELDS, MIGRATION_003_BOOKING_PERIODS,
    MIGRATION_004_FISCAL_ARCHIVE_APPEND_ONLY, MIGRATION_005_TICKET_DELIVERIES,
    MIGRATION_006_ORIGINAL_PRINTS, MIGRATION_007_GERMAN_LANGUAGE,
    MIGRATION_008_MEAL_VOUCHER_PAYMENTS, MIGRATION_009_SHIFTS_AND_PRE_BILL,
    MIGRATION_010_PENDING_SIGNS, MIGRATION_011_TABLE_PLAN, MIGRATION_028_PRESENCE_REGISTRATION,
    SCHEMA_SQL,
};

#[derive(Debug, Clone, Copy)]
struct Migration {
    version: i64,
    name: &'static str,
    sql: &'static str,
}

/// The migration registry. Strictly ordered by `version`.
const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "initial-schema",
        sql: SCHEMA_SQL,
    },
    Migration {
        version: 2,
        name: "catalogue-fiscal-fields",
        sql: MIGRATION_002_CATALOGUE_FISCAL_FIELDS,
    },
    Migration {
        version: 3,
        name: "booking-periods",
        sql: MIGRATION_003_BOOKING_PERIODS,
    },
    Migration {
        version: 4,
        name: "fiscal-archive-append-only",
        sql: MIGRATION_004_FISCAL_ARCHIVE_APPEND_ONLY,
    },
    Migration {
        version: 5,
        name: "ticket-deliveries",
        sql: MIGRATION_005_TICKET_DELIVERIES,
    },
    Migration {
        version: 6,
        name: "original-prints",
        sql: MIGRATION_006_ORIGINAL_PRINTS,
    },
    Migration {
        version: 7,
        name: "german-language",
        sql: MIGRATION_007_GERMAN_LANGUAGE,
    },
    Migration {
        version: 8,
        name: "meal-voucher-payments",
        sql: MIGRATION_008_MEAL_VOUCHER_PAYMENTS,
    },
    Migration {
        version: 9,
        name: "shifts-and-pre-bill",
        sql: MIGRATION_009_SHIFTS_AND_PRE_BILL,
    },
    Migration {
        version: 10,
        name: "pending-signs",
        sql: MIGRATION_010_PENDING_SIGNS,
    },
    Migration {
        version: 11,
        name: "table-plan",
        sql: MIGRATION_011_TABLE_PLAN,
    },
    // Versions 20 to 27 are taken (HUBRISE_MIGRATIONS, CATALOG_MIGRATIONS,
    // EFT_MIGRATIONS below); 28 is presence registration; 30 and 31 are
    // TILL_MIGRATIONS below; 70 is staff badges (after the other lanes'
    // ranges, see below).
    Migration {
        version: 28,
        name: "presence-registration",
        sql: MIGRATION_028_PRESENCE_REGISTRATION,
    },
    // 30, 31, 40 to 4x and 60 to 6x are taken by other lanes of the v1.0
    // work; 70 is staff badges.
    Migration {
        version: 70,
        name: "staff-badges",
        sql: crate::schema_badges::MIGRATION_070_STAFF_BADGES,
    },
    // Future schema diffs go here, as a new entry rather than an edit
    // of an existing one. Versions 12 to 19 are kept for the certified
    // build; the HubRise integration starts at 20 (`HUBRISE_MIGRATIONS`).
];

/// Migrations of the linked card payment terminal (EFT), in the
/// certified binary on every installation: the table exists everywhere
/// and is written only when `pos.json` has a `payment_terminal`.
const EFT_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 27,
        name: "eft-payments",
        sql: crate::schema_eft::MIGRATION_027_EFT_PAYMENTS,
    },
    Migration {
        version: 107,
        name: "eft-manual-resolutions",
        sql: crate::schema_eft::MIGRATION_107_EFT_MANUAL_RESOLUTIONS,
    },
];

/// Migrations of the till additions (discounts, kitchen notes), in the
/// certified binary on every installation (28 is presence registration
/// in `MIGRATIONS`, 29 is left free).
const TILL_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 30,
        name: "till-discounts",
        sql: crate::schema_till::MIGRATION_030_TILL_DISCOUNTS,
    },
    Migration {
        version: 31,
        name: "kitchen-notes",
        sql: crate::schema_till::MIGRATION_031_KITCHEN_NOTES,
    },
];

/// Migrations of the invoicing, sold-out and menu editor group, in every build (V11-D2): 40 and
/// up, clear of the 12 to 19 hotfix range and of the lanes that claim 20 to 39. Gaps are allowed
/// by the runner.
const INVOICING_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 40,
        name: "invoicing",
        sql: crate::schema_invoicing::MIGRATION_040_INVOICING,
    },
    Migration {
        version: 41,
        name: "sold-out",
        sql: crate::schema_invoicing::MIGRATION_041_SOLD_OUT,
    },
    Migration {
        version: 42,
        name: "menu-editor",
        sql: crate::schema_invoicing::MIGRATION_042_MENU_EDITOR,
    },
];

/// Migrations of the owner features (60 to 63, `schema_owner.rs`),
/// in every build: 60 owner settings and alerts. The later tasks of the
/// lane append 61 allergens, 62 courses and 63 gift vouchers. Renumbering
/// at merge touches only `schema_owner.rs`, this slice and its test.
const OWNER_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 60,
        name: "owner-settings-alerts",
        sql: crate::schema_owner::MIGRATION_060_OWNER_SETTINGS_ALERTS,
    },
    Migration {
        version: 61,
        name: "allergens",
        sql: crate::schema_owner::MIGRATION_061_ALLERGENS,
    },
    Migration {
        version: 62,
        name: "courses",
        sql: crate::schema_owner::MIGRATION_062_COURSES,
    },
    Migration {
        version: 63,
        name: "gift-vouchers",
        sql: crate::schema_owner::MIGRATION_063_GIFT_VOUCHERS,
    },
];

/// Migrations of the `HubRise` integration (feature `hubrise`), from
/// version 20 (in the certified binary too).
#[cfg(feature = "hubrise")]
const HUBRISE_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 20,
        name: "hubrise-transport",
        sql: crate::schema_hubrise::MIGRATION_020_HUBRISE_TRANSPORT,
    },
    Migration {
        version: 22,
        name: "webshop-orders",
        sql: crate::schema_hubrise::MIGRATION_022_WEBSHOP_ORDERS,
    },
    Migration {
        version: 23,
        name: "price-changes",
        sql: crate::schema_hubrise::MIGRATION_023_PRICE_CHANGES,
    },
    Migration {
        version: 24,
        name: "platform-charges",
        sql: crate::schema_hubrise::MIGRATION_024_PLATFORM_CHARGES,
    },
    Migration {
        version: 25,
        name: "integration-switch",
        sql: crate::schema_hubrise::MIGRATION_025_INTEGRATION_SWITCH,
    },
    Migration {
        version: 94,
        name: "pili-api",
        sql: crate::schema_hubrise::MIGRATION_094_PILI_API,
    },
    Migration {
        version: 113,
        name: "online-order-cancel-and-slip",
        sql: crate::schema_hubrise::MIGRATION_113_ONLINE_ORDER_CANCEL_AND_SLIP,
    },
];

/// Migrations of the menu mirrored from an external catalog (feature
/// `catalog-sync`, which `hubrise` turns on).
#[cfg(feature = "catalog-sync")]
const CATALOG_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 21,
        name: "catalog-sync",
        sql: crate::schema_catalog::MIGRATION_021_CATALOG_SYNC,
    },
    Migration {
        version: 26,
        name: "product-codes",
        sql: crate::schema_catalog::MIGRATION_026_PRODUCT_CODES,
    },
];

/// The sale by weight (every build).
const WEIGHT_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 80,
        name: "sale-by-weight",
        sql: crate::schema_weight::MIGRATION_080_SALE_BY_WEIGHT,
    },
    Migration {
        version: 81,
        name: "bowl-options",
        sql: crate::schema_weight::MIGRATION_081_BOWL_OPTIONS,
    },
];

/// The numbered takeaway (every build): the number of the day and the
/// optional customer name and phone of a takeaway sale, then the takeaway
/// paid on collection (106 is the signing recovery's).
const TAKEAWAY_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 90,
        name: "takeaway-tags",
        sql: crate::schema_takeaway::MIGRATION_090_TAKEAWAY_TAGS,
    },
    Migration {
        version: 108,
        name: "takeaway-pay-on-collection",
        sql: crate::schema_takeaway::MIGRATION_108_PAY_ON_COLLECTION,
    },
];

/// The split bill (every build): one order per person's bill, taken from the
/// units of a table's order.
const SPLIT_MIGRATIONS: &[Migration] = &[Migration {
    version: 109,
    name: "bill-splits",
    sql: crate::schema_split::MIGRATION_109_BILL_SPLITS,
}];

/// The declared departures (every build): the hour somebody who forgot "Fin
/// de service" left at.
const SHIFTS_MIGRATIONS: &[Migration] = &[Migration {
    version: 112,
    name: "shift-departures",
    sql: crate::schema_shifts::MIGRATION_112_SHIFT_DEPARTURES,
}];

/// The table zones and the covers (every build): the names of the zone
/// letters of the table plan and the number of guests of an order.
const ZONES_MIGRATIONS: &[Migration] = &[Migration {
    version: 91,
    name: "table-zones-covers",
    sql: crate::schema_zones::MIGRATION_091_TABLE_ZONES_COVERS,
}];

/// The favourites cache (every build): the ranking of the best sellers
/// behind the "Favoris" tab of the order screen.
const FAVOURITES_MIGRATIONS: &[Migration] = &[Migration {
    version: 92,
    name: "favourites-cache",
    sql: crate::schema_favourites::MIGRATION_092_FAVOURITES_CACHE,
}];

/// The manager PIN kept for the discounts of one order (every build): the
/// audit rows of the till discounts say whether the PIN was reused.
const PIN_REUSE_MIGRATIONS: &[Migration] = &[Migration {
    version: 93,
    name: "till-discount-pin-reuse",
    sql: crate::schema_till::MIGRATION_093_PIN_REUSE,
}];

/// The two-way catalog sync with pili-api (every build): the journal of the
/// menu changes, their push state, the per-field clock and the sync cursor.
const CATALOG_CHANGES_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 95,
        name: "catalog-changes",
        sql: crate::schema_menu_sync::MIGRATION_095_CATALOG_CHANGES,
    },
    Migration {
        version: 96,
        name: "catalog-pull",
        sql: crate::schema_menu_sync::MIGRATION_096_CATALOG_PULL,
    },
    Migration {
        version: 97,
        name: "catalog-error-codes",
        sql: crate::schema_menu_sync::MIGRATION_097_CATALOG_ERROR_CODES,
    },
    Migration {
        version: 98,
        name: "catalog-export-id",
        sql: crate::schema_menu_sync::MIGRATION_098_CATALOG_EXPORT_ID,
    },
    Migration {
        version: 99,
        name: "catalog-sent-exports",
        sql: crate::schema_menu_sync::MIGRATION_099_CATALOG_SENT_EXPORTS,
    },
    Migration {
        version: 100,
        name: "catalog-holds-publish",
        sql: crate::schema_menu_sync::MIGRATION_100_CATALOG_HOLDS_PUBLISH,
    },
];

/// The database review fixes (2026-12-17, `schema_integrity.rs`), every build: 101 the
/// indexes of the hot paths, 103 the indexes of the archive look-ups and the raw FDM answer
/// column, 104 the integrity
/// triggers.
const INTEGRITY_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 101,
        name: "hot-path-indexes",
        sql: crate::schema_integrity::MIGRATION_101_HOT_PATH_INDEXES,
    },
    Migration {
        version: 103,
        name: "archive-lookups-raw-answer",
        sql: crate::schema_integrity::MIGRATION_103_ARCHIVE_LOOKUP_INDEXES,
    },
    Migration {
        version: 104,
        name: "integrity-triggers",
        sql: crate::schema_integrity::MIGRATION_104_INTEGRITY_TRIGGERS,
    },
];

/// The review fixes that need the `HubRise` tables: 102 the price changes by line.
#[cfg(feature = "hubrise")]
const INTEGRITY_HUBRISE_MIGRATIONS: &[Migration] = &[Migration {
    version: 102,
    name: "price-change-line-index",
    sql: crate::schema_integrity::MIGRATION_102_PRICE_CHANGE_LINE_INDEX,
}];

/// The signing recovery additions (every build, 105, 106, 110 and 111).
const SIGNING_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 105,
        name: "pending-sign-closures",
        sql: crate::schema_signing::MIGRATION_105_PENDING_SIGN_CLOSURES,
    },
    Migration {
        version: 106,
        name: "late-sign-answers",
        sql: crate::schema_signing::MIGRATION_106_LATE_SIGN_ANSWERS,
    },
    Migration {
        version: 110,
        name: "unshown-sign-answers",
        sql: crate::schema_signing::MIGRATION_110_UNSHOWN_SIGN_ANSWERS,
    },
    Migration {
        version: 111,
        name: "request-of-event",
        sql: crate::schema_signing::MIGRATION_111_REQUEST_OF_EVENT,
    },
];

/// Every migration this build knows, in ascending version order.
fn registry() -> Vec<Migration> {
    let mut all = MIGRATIONS.to_vec();
    all.extend_from_slice(EFT_MIGRATIONS);
    all.extend_from_slice(TILL_MIGRATIONS);
    all.extend_from_slice(INVOICING_MIGRATIONS);
    all.extend_from_slice(OWNER_MIGRATIONS);
    all.extend_from_slice(WEIGHT_MIGRATIONS);
    all.extend_from_slice(TAKEAWAY_MIGRATIONS);
    all.extend_from_slice(SPLIT_MIGRATIONS);
    all.extend_from_slice(SHIFTS_MIGRATIONS);
    all.extend_from_slice(ZONES_MIGRATIONS);
    all.extend_from_slice(FAVOURITES_MIGRATIONS);
    all.extend_from_slice(PIN_REUSE_MIGRATIONS);
    all.extend_from_slice(CATALOG_CHANGES_MIGRATIONS);
    all.extend_from_slice(INTEGRITY_MIGRATIONS);
    all.extend_from_slice(SIGNING_MIGRATIONS);
    #[cfg(feature = "hubrise")]
    all.extend_from_slice(HUBRISE_MIGRATIONS);
    #[cfg(feature = "hubrise")]
    all.extend_from_slice(INTEGRITY_HUBRISE_MIGRATIONS);
    #[cfg(feature = "catalog-sync")]
    all.extend_from_slice(CATALOG_MIGRATIONS);
    all.sort_by_key(|m| m.version);
    all
}

/// How [`run_migrations_with`] treats a database.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MigrateOptions {
    /// Open a database that a newer build migrated (it recorded versions this build does not
    /// know). Off by default: such a build would write to a schema it does not know (review
    /// P22). Only for an explicit technician override, never by default.
    pub allow_unknown_versions: bool,
}

/// The versions of the feature-gated lanes, with their names: a build without the feature
/// does not run them, but they are not from a newer build, so they never count as a
/// downgrade. Kept equal to the gated slices below by a test.
///
/// Migrations 105, 107, 108 and 109, added on other branches of this campaign, are ungated (every
/// build runs them), so they do not belong here: a build that lacks them is an older build
/// and refuses a database that has them, unless overridden.
const GATED_VERSIONS: &[(i64, &str)] = &[
    (20, "hubrise-transport"),
    (21, "catalog-sync"),
    (22, "webshop-orders"),
    (23, "price-changes"),
    (24, "platform-charges"),
    (25, "integration-switch"),
    (26, "product-codes"),
    (94, "pili-api"),
    (102, "price-change-line-index"),
    (113, "online-order-cancel-and-slip"),
];

/// Run all pending migrations. Idempotent - a second call is a no-op. A database that a
/// newer build migrated is refused (see [`MigrateOptions`]).
pub fn run_migrations(conn: &Connection) -> Result<(), rusqlite::Error> {
    run_migrations_with(conn, MigrateOptions::default())
}

/// [`run_migrations`] with explicit options.
pub fn run_migrations_with(
    conn: &Connection,
    options: MigrateOptions,
) -> Result<(), rusqlite::Error> {
    // PRAGMAs must run outside of transactions and must run before the
    // migration tracker query (WAL changes journal mode).
    conn.execute_batch("PRAGMA journal_mode=WAL;")?;
    // Every commit reaches the disk before it returns, in WAL mode too:
    // a sign request is stored before it is sent.
    conn.execute_batch("PRAGMA synchronous=FULL;")?;
    conn.execute_batch("PRAGMA foreign_keys=ON;")?;
    // A deleted or cleared value is overwritten with zeros, not left in a free page of the
    // file (and of its backups): the customer e-mails and phones purged after 72 hours.
    conn.execute_batch("PRAGMA secure_delete=ON;")?;

    conn.execute(
        "CREATE TABLE IF NOT EXISTS _migrations_applied (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            applied_at TEXT NOT NULL DEFAULT (datetime('now'))
        )",
        [],
    )?;

    backfill_legacy_db(conn)?;
    check_applied_names(conn, options)?;

    let applied = applied_versions(conn)?;
    for m in &registry() {
        if applied.contains(&m.version) {
            continue;
        }
        let sql = repaired_sql(conn, m)?;
        apply_one(conn, m.version, m.name, &sql)?;
    }
    Ok(())
}

/// The `peppol_deliveries` table as migration 1 creates it today. The table was added to
/// `SCHEMA_SQL` after the versioned runner existed, so a database that recorded version 1
/// before that edit, or a pre-versioning one stamped "backfilled" without running the SQL,
/// lacks it, and migration 40, which alters it, would fail and keep the till from starting.
const PEPPOL_DELIVERIES_V1: &str = r"
CREATE TABLE IF NOT EXISTS peppol_deliveries (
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
);
CREATE INDEX IF NOT EXISTS idx_peppol_deliveries_invoice
    ON peppol_deliveries(invoice_no);
";

/// The SQL to run for migration `m` on this database: its own, after the creation of what an
/// older migration 1 did not make and `m` needs (review P21). The applied migrations keep
/// their recorded name and text; only the database that lacks the table gets it.
fn repaired_sql(conn: &Connection, m: &Migration) -> Result<String, rusqlite::Error> {
    if m.version == 40 && !table_exists(conn, "peppol_deliveries")? {
        return Ok(format!("{PEPPOL_DELIVERIES_V1}{}", m.sql));
    }
    Ok(m.sql.to_string())
}

fn table_exists(conn: &Connection, name: &str) -> Result<bool, rusqlite::Error> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |row| row.get(0),
    )
}

/// Apply one migration and record it, in one transaction. On any failure,
/// including a COMMIT that SQLite refuses (a deferred foreign key violation, a
/// full disk), the transaction is rolled back so the connection never stays
/// inside `BEGIN IMMEDIATE`.
fn apply_one(
    conn: &Connection,
    version: i64,
    name: &str,
    sql: &str,
) -> Result<(), rusqlite::Error> {
    // IMMEDIATE forces SQLite to acquire a write lock up-front so
    // we don't discover mid-migration that another connection is
    // holding the DB.
    conn.execute_batch("BEGIN IMMEDIATE;")?;
    let result = conn
        .execute_batch(sql)
        .and_then(|()| {
            conn.execute(
                "INSERT INTO _migrations_applied (version, name) VALUES (?, ?)",
                rusqlite::params![version, name],
            )
            .map(|_| ())
        })
        .and_then(|()| conn.execute_batch("COMMIT;"));
    if let Err(e) = result {
        // After a failed COMMIT the transaction is still open; a failed
        // statement may already have ended it, in which case this is a no-op error.
        let _ = conn.execute_batch("ROLLBACK;");
        return Err(e);
    }
    Ok(())
}

/// For databases created by the pre-versioning runner (one-shot
/// `SCHEMA_SQL)`: if `fiscal_events` exists and `_migrations_applied` is
/// empty, mark v1 as already-applied so we don't re-run it.
fn backfill_legacy_db(conn: &Connection) -> Result<(), rusqlite::Error> {
    let already_tracked: i64 =
        conn.query_row("SELECT COUNT(*) FROM _migrations_applied", [], |row| {
            row.get(0)
        })?;
    if already_tracked > 0 {
        return Ok(());
    }
    let has_fiscal_events: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master
         WHERE type='table' AND name='fiscal_events'",
        [],
        |row| row.get(0),
    )?;
    if has_fiscal_events > 0 {
        // Old-style DB: schema is already there, just record it.
        conn.execute(
            "INSERT INTO _migrations_applied (version, name) VALUES (1, 'initial-schema (backfilled)')",
            [],
        )?;
    }
    Ok(())
}

/// Refuse a database where a version this build knows was applied
/// under another name: the same number reused for two different
/// schema changes (a certified hotfix and a `HubRise` table, say) would
/// otherwise be skipped as "already applied" and the schema would
/// silently lack it. A version this build does not know at all (not even as a feature-gated
/// one) comes from a newer build: it is refused unless `options` allow it (review P22), as
/// this build would otherwise run on a schema it does not know.
fn check_applied_names(conn: &Connection, options: MigrateOptions) -> Result<(), rusqlite::Error> {
    let mut stmt = conn.prepare("SELECT version, name FROM _migrations_applied")?;
    let applied = stmt
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (version, name) in applied {
        let Some(known) = registry().into_iter().find(|m| m.version == version) else {
            let gated = GATED_VERSIONS
                .iter()
                .any(|(v, n)| *v == version && *n == name);
            if gated || options.allow_unknown_versions {
                continue;
            }
            return Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_MISMATCH),
                Some(format!(
                    "migration {version} ({name:?}) was applied by a newer build, \
                     this build does not know it: refusing to open the database"
                )),
            ));
        };
        let backfilled = version == 1 && name == format!("{} (backfilled)", known.name);
        if name != known.name && !backfilled {
            return Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_MISMATCH),
                Some(format!(
                    "migration {version} was applied as {name:?}, this build knows it as {:?}",
                    known.name
                )),
            ));
        }
    }
    Ok(())
}

/// The applied versions this build does not know (from a newer build), with their names, so
/// a caller that opened the database with [`MigrateOptions::allow_unknown_versions`] can say
/// which. Empty on a database without the tracker table.
pub fn unknown_applied_versions(conn: &Connection) -> Result<Vec<(i64, String)>, rusqlite::Error> {
    if !table_exists(conn, "_migrations_applied")? {
        return Ok(Vec::new());
    }
    let mut stmt =
        conn.prepare("SELECT version, name FROM _migrations_applied ORDER BY version")?;
    let applied = stmt
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let known = registry();
    Ok(applied
        .into_iter()
        .filter(|(version, name)| {
            !known.iter().any(|m| m.version == *version)
                && !GATED_VERSIONS
                    .iter()
                    .any(|(v, n)| v == version && n == name)
        })
        .collect())
}

fn applied_versions(conn: &Connection) -> Result<Vec<i64>, rusqlite::Error> {
    let mut stmt = conn.prepare("SELECT version FROM _migrations_applied")?;
    let rows = stmt.query_map([], |row| row.get::<_, i64>(0))?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "hubrise")]
    use rusqlite::OptionalExtension;

    /// The certified versions, then those of `HubRise` when the feature is on.
    fn all_versions() -> Vec<i64> {
        registry().iter().map(|m| m.version).collect()
    }

    /// A migration that ran on a till never runs again there: changing its
    /// SQL would leave two tills of one version with two schemas. A new
    /// migration adds its line to `migrations.sha256`; a line never changes.
    #[test]
    fn a_shipped_migration_never_changes() {
        use sha2::{Digest, Sha256};
        use std::fmt::Write as _;
        let known: Vec<&str> = include_str!("migrations.sha256").lines().collect();
        for m in registry() {
            let mut line = format!("{} ", m.version);
            for byte in Sha256::digest(m.sql.as_bytes()) {
                write!(line, "{byte:02x}").unwrap();
            }
            write!(line, " {}", m.name).unwrap();
            assert!(known.contains(&line.as_str()), "{line}");
        }
    }

    #[test]
    fn a_refused_commit_is_rolled_back_and_leaves_no_open_transaction() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys=ON;
             CREATE TABLE _migrations_applied (
                 version INTEGER PRIMARY KEY, name TEXT NOT NULL,
                 applied_at TEXT NOT NULL DEFAULT (datetime('now')));
             CREATE TABLE parent (id INTEGER PRIMARY KEY);",
        )
        .unwrap();
        // A deferred foreign key violation only fails at COMMIT.
        let err = apply_one(
            &conn,
            999,
            "broken",
            "CREATE TABLE child (p INTEGER REFERENCES parent(id) DEFERRABLE INITIALLY DEFERRED);
             INSERT INTO child VALUES (42);",
        );
        assert!(err.is_err());
        assert!(
            conn.is_autocommit(),
            "the connection must not stay inside BEGIN IMMEDIATE"
        );
        // The failed migration left nothing behind and the next one can run.
        let tables: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'child'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tables, 0);
        apply_one(&conn, 1000, "fine", "CREATE TABLE ok (a INTEGER);").unwrap();
    }

    #[test]
    fn the_certified_migrations_are_1_to_10() {
        let certified: Vec<i64> = MIGRATIONS.iter().map(|m| m.version).take(10).collect();
        assert_eq!(certified, (1..=10).collect::<Vec<_>>());
    }

    /// Migration 11 (the table plan) follows them, still below the 20 of `HubRise`;
    /// then 28 (presence registration), then 70 (staff badges), in every
    /// build.
    #[test]
    fn the_base_migrations_are_the_certified_ones_then_presence_then_badges() {
        let base: Vec<(i64, &str)> = MIGRATIONS.iter().map(|m| (m.version, m.name)).collect();
        assert_eq!(base.len(), 13);
        assert_eq!(base[10], (11, "table-plan"));
        assert_eq!(base[11], (28, "presence-registration"));
        assert_eq!(base[12], (70, "staff-badges"));
    }

    #[test]
    fn presence_registration_adds_its_columns_with_safe_defaults() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute(
            "INSERT INTO users (insz, name, role) VALUES ('11111111111', 'A', 'waiter')",
            [],
        )
        .unwrap();
        let flag: i64 = conn
            .query_row("SELECT presence_only FROM users", [], |r| r.get(0))
            .unwrap();
        assert_eq!(flag, 0);
        // The CHECK refuses anything but 0 or 1.
        assert!(
            conn.execute("UPDATE users SET presence_only = 2", [])
                .is_err()
        );
        conn.execute(
            "INSERT INTO staff_shifts (user_insz, started_at) VALUES ('11111111111', 'x')",
            [],
        )
        .unwrap();
        let (a, b): (Option<String>, Option<String>) = conn
            .query_row("SELECT started_by, ended_by FROM staff_shifts", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((a, b), (None, None));
    }

    #[test]
    fn an_existing_database_keeps_its_users_unflagged_and_does_not_rerun_28() {
        // A database at version 27 (before this migration).
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO users (insz, name, role) VALUES ('11111111111', 'A', 'waiter');
             UPDATE users SET presence_only = 1;
             ALTER TABLE users DROP COLUMN presence_only;
             ALTER TABLE staff_shifts DROP COLUMN started_by;
             ALTER TABLE staff_shifts DROP COLUMN ended_by;
             DELETE FROM _migrations_applied WHERE version = 28;",
        )
        .unwrap();
        run_migrations(&conn).unwrap();
        let flag: i64 = conn
            .query_row("SELECT presence_only FROM users", [], |r| r.get(0))
            .unwrap();
        assert_eq!(flag, 0, "existing users keep 0");
        // A second run does not add the columns again (it would fail).
        run_migrations(&conn).unwrap();
        let applied: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM _migrations_applied WHERE version = 28",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(applied, 1);
    }

    /// The payment terminal's table is migration 27 and its manual
    /// resolutions 107, in every build.
    #[test]
    fn the_eft_migrations_are_27_and_107_and_in_every_build() {
        let eft: Vec<(i64, &str)> = EFT_MIGRATIONS.iter().map(|m| (m.version, m.name)).collect();
        assert_eq!(
            eft,
            vec![(27, "eft-payments"), (107, "eft-manual-resolutions")]
        );
        assert!(all_versions().contains(&27));
        assert!(all_versions().contains(&107));
        // It keeps clear of the reserved 12 to 19.
        assert!(EFT_MIGRATIONS.iter().all(|m| m.version >= 20));
    }

    /// The till discounts are migration 30 and the kitchen notes 31, in
    /// every build, after 28 (presence registration) and before the
    /// invoicing block (40 to 42), the owner block (60 to 63) and 70 (staff
    /// badges), 80 and 81 (scale), then 90 (takeaway tags), 91 (table zones and covers) and 92 (favourites cache) and 93 (PIN reuse flag of the till discounts), then 94 (pili-api link), 95 (catalog changes), 96 (catalog pull), 97 (catalog error codes), 98 (catalog export id), 99 (catalog sent exports) and 100 (catalog holds and publish), then 101 (hot path indexes), 103 (archive look-up indexes), 104 (integrity triggers), 105 (sign request closures), 106 (late sign answers), 107 (manual card payment resolutions), 108 (takeaway paid on collection), 109 (split bills), 110 (unshown sign answers), 111 (request of an event) and, with the online orders schema, 102 (price change index); 29 stays free.
    #[test]
    fn the_till_migrations_are_30_and_31_in_every_build() {
        let till: Vec<(i64, &str)> = TILL_MIGRATIONS
            .iter()
            .map(|m| (m.version, m.name))
            .collect();
        assert_eq!(till, vec![(30, "till-discounts"), (31, "kitchen-notes")]);
        let versions = all_versions();
        assert!(!versions.contains(&29));
        // 94 (the pili-api link) comes with the online orders schema.
        assert_eq!(versions.contains(&94), cfg!(feature = "hubrise"));
        // 102 (the price change index) needs the online orders schema too.
        assert_eq!(versions.contains(&102), cfg!(feature = "hubrise"));
        // 113 (a cancelled online order, its kitchen slip) as well.
        assert_eq!(versions.contains(&113), cfg!(feature = "hubrise"));
        let from_28: Vec<i64> = versions
            .into_iter()
            .filter(|v| *v >= 28 && ![94, 102, 113].contains(v))
            .collect();
        assert_eq!(
            from_28,
            vec![
                28, 30, 31, 40, 41, 42, 60, 61, 62, 63, 70, 80, 81, 90, 91, 92, 93, 95, 96, 97, 98,
                99, 100, 101, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112
            ]
        );
    }

    /// The catalog change journal is migration 95, in every build: the
    /// journal is append-only, a settled push state never changes, the
    /// cursor starts without a baseline.
    #[test]
    fn v95_keeps_the_catalog_journal_append_only_and_settled_states_final() {
        let names: Vec<(i64, &str)> = CATALOG_CHANGES_MIGRATIONS
            .iter()
            .map(|m| (m.version, m.name))
            .collect();
        assert_eq!(
            names,
            vec![
                (95, "catalog-changes"),
                (96, "catalog-pull"),
                (97, "catalog-error-codes"),
                (98, "catalog-export-id"),
                (99, "catalog-sent-exports"),
                (100, "catalog-holds-publish")
            ]
        );
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        let (version, baseline): (Option<i64>, String) = conn
            .query_row(
                "SELECT changes_version, baseline FROM catalog_sync_cursor WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((version, baseline.as_str()), (None, "none"));
        conn.execute_batch(
            "INSERT INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at)
                VALUES ('c1', 'pos', 'Marie', 'item', 'pos-i1', 'price_cents', '1250',
                        '2026-12-12T18:01:02.000+01:00');
             INSERT INTO catalog_change_state (change_id) VALUES ('c1');",
        )
        .unwrap();
        for sql in [
            "UPDATE catalog_changes SET value_json = '1300'",
            "DELETE FROM catalog_changes",
            "DELETE FROM catalog_change_state",
        ] {
            assert!(conn.execute(sql, []).is_err(), "{sql} is refused");
        }
        // A bad origin, entity or state is refused.
        assert!(
            conn.execute(
                "INSERT INTO catalog_changes
                    (change_id, origin, author, entity, key, field, value_json, changed_at)
                 VALUES ('c2', 'hubrise', 'x', 'item', 'k', 'f', '1', 't')",
                [],
            )
            .is_err()
        );
        assert!(
            conn.execute(
                "UPDATE catalog_change_state SET state = 'gone' WHERE change_id = 'c1'",
                []
            )
            .is_err()
        );
        // Pending moves (attempts, then a final state); a final state stays.
        conn.execute(
            "UPDATE catalog_change_state SET attempts = attempts + 1 WHERE change_id = 'c1'",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE catalog_change_state SET state = 'applied', remote_version = 7
             WHERE change_id = 'c1'",
            [],
        )
        .unwrap();
        assert!(
            conn.execute(
                "UPDATE catalog_change_state SET state = 'pending' WHERE change_id = 'c1'",
                []
            )
            .is_err()
        );
        // The field clock is a cache: rewritten in place.
        for change in ["c1", "c3"] {
            conn.execute(
                "INSERT INTO catalog_field_clock (entity, key, field, changed_at, change_id, origin)
                 VALUES ('item', 'pos-i1', 'price_cents', 't', ?1, 'pos')
                 ON CONFLICT(entity, key, field) DO UPDATE SET change_id = excluded.change_id",
                [change],
            )
            .unwrap();
            let (rows, last): (i64, String) = conn
                .query_row(
                    "SELECT COUNT(*), MAX(change_id) FROM catalog_field_clock",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(
                (rows, last.as_str()),
                (1, change),
                "one row, the last change"
            );
        }
    }

    /// No INSERT can rewrite a row of the catalog journal or its state:
    /// `INSERT OR REPLACE` would delete the old row without any DELETE
    /// trigger (recursive triggers are off), so BEFORE INSERT refuses it.
    #[test]
    fn v95_refuses_insert_or_replace_and_a_state_starts_pending() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at)
                VALUES ('c1', 'pos', 'Marie', 'item', 'pos-i1', 'price_cents', '1250',
                        '2026-12-12T18:01:02.000+01:00');
             INSERT INTO catalog_change_state (change_id) VALUES ('c1');
             UPDATE catalog_change_state SET state = 'applied' WHERE change_id = 'c1';",
        )
        .unwrap();
        // INSERT OR REPLACE cannot rewrite a row either (no DELETE
        // trigger runs for a REPLACE), and a state starts pending.
        for sql in [
            "INSERT OR REPLACE INTO catalog_changes
                (id, change_id, origin, author, entity, key, field, value_json, changed_at)
             VALUES (1, 'c9', 'pos', 'x', 'item', 'pos-i1', 'price_cents', '1', 't')",
            "INSERT OR REPLACE INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at)
             VALUES ('c1', 'pos', 'x', 'item', 'pos-i1', 'price_cents', '1', 't')",
            "INSERT OR REPLACE INTO catalog_change_state (change_id) VALUES ('c1')",
            "INSERT OR IGNORE INTO catalog_change_state (change_id) VALUES ('c1')",
        ] {
            assert!(conn.execute(sql, []).is_err(), "{sql} is refused");
        }
        let kept: (String, String, String) = conn
            .query_row(
                "SELECT c.value_json, s.state, c.author FROM catalog_changes c
                 JOIN catalog_change_state s ON s.change_id = c.change_id",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(kept, ("1250".into(), "applied".into(), "Marie".into()));
        conn.execute_batch(
            "INSERT INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at)
                VALUES ('c2', 'pos', 'Marie', 'item', 'pos-i1', 'price_cents', '1300', 't');",
        )
        .unwrap();
        assert!(
            conn.execute(
                "INSERT INTO catalog_change_state (change_id, state) VALUES ('c2', 'applied')",
                []
            )
            .is_err(),
            "a state starts pending"
        );
        conn.execute(
            "INSERT INTO catalog_change_state (change_id) VALUES ('c2')",
            [],
        )
        .unwrap();
    }

    /// The PIN reuse flag of the till discounts is migration 93, in every
    /// build: old audit rows read 0 and the trail stays append-only.
    #[test]
    fn v93_adds_the_pin_reuse_flag_and_keeps_the_trail_append_only() {
        let reuse: Vec<(i64, &str)> = PIN_REUSE_MIGRATIONS
            .iter()
            .map(|m| (m.version, m.name))
            .collect();
        assert_eq!(reuse, vec![(93, "till-discount-pin-reuse")]);
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO orders (id, order_type, status, user_insz)
                VALUES (1, 'takeaway', 'open', '12345678958');
             INSERT INTO till_discounts
                (order_id, action, kind, amount_cents, change_id, grouping_id, reason_code, manager_insz)
                VALUES (1, 'apply', 'free', -100, 'TILL-FREE', 1, 'other', '12345678958');",
        )
        .unwrap();
        let flag: i64 = conn
            .query_row("SELECT pin_reused FROM till_discounts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(flag, 0, "a row written without the flag reads 0");
        // Only 0 and 1 are flags, and the row cannot be rewritten.
        assert!(
            conn.execute(
                "INSERT INTO till_discounts
                    (order_id, action, kind, amount_cents, change_id, grouping_id, reason_code, manager_insz, pin_reused)
                 VALUES (1, 'apply', 'free', -1, 'TILL-FREE', 2, 'other', '12345678958', 2)",
                [],
            )
            .is_err()
        );
        assert!(
            conn.execute("UPDATE till_discounts SET pin_reused = 1", [])
                .is_err()
        );
        // A second run does not add the column again (it would fail).
        run_migrations(&conn).unwrap();
    }

    /// The favourites cache is migration 92, in every build: two small local
    /// tables, no fiscal table touched.
    #[test]
    fn v92_adds_the_favourites_cache_tables() {
        let favourites: Vec<(i64, &str)> = FAVOURITES_MIGRATIONS
            .iter()
            .map(|m| (m.version, m.name))
            .collect();
        assert_eq!(favourites, vec![(92, "favourites-cache")]);
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        for table in ["favourites_top_sold", "favourites_cache_meta"] {
            let columns: i64 = conn
                .query_row(
                    &format!("SELECT COUNT(*) FROM pragma_table_info('{table}')"),
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(columns >= 2, "{table}");
        }
    }

    /// The table zones and the covers are migration 91, in every build: the
    /// plan and its log gain the zone names (the log stays append-only) and an
    /// order can hold its covers.
    #[test]
    fn v91_adds_the_zone_names_and_the_order_covers_and_keeps_the_log_append_only() {
        let zones: Vec<(i64, &str)> = ZONES_MIGRATIONS
            .iter()
            .map(|m| (m.version, m.name))
            .collect();
        assert_eq!(zones, vec![(91, "table-zones-covers")]);
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        for table in ["table_plan", "table_plan_log"] {
            let columns: Vec<String> = conn
                .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            assert!(columns.contains(&"zone_names".to_string()), "{table}");
        }
        conn.execute(
            "INSERT INTO table_plan_log (plan, zone_names, source) VALUES ('A 1-4', 'A \u{b7} Salle', 'config')",
            [],
        )
        .unwrap();
        assert!(
            conn.execute("UPDATE table_plan_log SET zone_names = ''", [])
                .is_err()
        );
        assert!(conn.execute("DELETE FROM table_plan_log", []).is_err());
        let covers: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('order_covers')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(covers, 3);
    }

    #[test]
    fn v30_marks_price_change_entries_and_keeps_the_audit_append_only() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        // Applied once; a second run is a no-op.
        run_migrations(&conn).unwrap();
        let applied: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM _migrations_applied WHERE version = 30",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(applied, 1);

        conn.execute_batch(
            "INSERT INTO categories (id, sort_order) VALUES (1, 0);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code) VALUES (1, 1, 650, 'A');
             INSERT INTO orders (id, table_number, order_type, status, user_insz, created_at)
                VALUES (1, 1, 'dine_in', 'open', '12345678958', '2026-10-17T10:00:00Z');
             INSERT INTO order_entries (id, order_id, line_id, menu_item_id, quantity, unit_price_cents,
                                        vat_code, name, department_id, department_name, kind, created_at)
                VALUES (1, 1, 1, 1, 2, 650, 'A', 'Sake', '1', 'D', 'entry', '2026-10-17T10:00:00Z');",
        )
        .unwrap();
        // The mark is NULL or `price_change`, nothing else.
        let entry = |till_op: &str| {
            conn.execute(
                &format!(
                    "INSERT INTO order_entries (order_id, line_id, menu_item_id, quantity,
                        unit_price_cents, vat_code, name, department_id, department_name, kind,
                        created_at, till_op)
                     VALUES (1, 1, 1, -2, 650, 'A', 'Sake', '1', 'D', 'correction',
                        '2026-10-17T10:00:00Z', {till_op})"
                ),
                [],
            )
        };
        assert!(entry("'other'").is_err());
        assert!(entry("'price_change'").is_ok());
        // Once set, never rewritten (the older trigger does not list the column).
        assert!(
            conn.execute(
                "UPDATE order_entries SET till_op = NULL WHERE till_op IS NOT NULL",
                []
            )
            .is_err()
        );
        assert!(
            conn.execute(
                "UPDATE order_entries SET till_op = 'price_change' WHERE id = 1",
                []
            )
            .is_err()
        );

        let insert = |action: &str, kind: &str| {
            conn.execute(
                &format!(
                    "INSERT INTO till_discounts (order_id, action, kind, amount_cents, change_id,
                        grouping_id, reason_code, manager_insz)
                     VALUES (1, {action}, {kind}, -100, 'TILL-DISCOUNT', 1, 'other', '12345678958')"
                ),
                [],
            )
        };
        assert!(insert("'apply'", "'percent'").is_ok());
        assert!(insert("'apply'", "'bogus'").is_err());
        assert!(insert("'bogus'", "'percent'").is_err());
        // A removal carries no kind.
        assert!(insert("'remove'", "'percent'").is_err());
        assert!(insert("'remove'", "NULL").is_ok());
        assert!(conn.execute("DELETE FROM till_discounts", []).is_err());
        assert!(
            conn.execute("UPDATE till_discounts SET amount_cents = 0", [])
                .is_err()
        );
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM till_discounts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 2);
    }

    #[test]
    fn v31_adds_the_kitchen_note_columns_to_the_order_lines() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        // Applied once; a second run is a no-op.
        run_migrations(&conn).unwrap();
        let applied: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM _migrations_applied WHERE version = 31",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(applied, 1);

        conn.execute_batch(
            "INSERT INTO categories (id, sort_order) VALUES (1, 0);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code) VALUES (1, 1, 650, 'A');
             INSERT INTO orders (id, table_number, order_type, status, user_insz, created_at)
                VALUES (1, 1, 'dine_in', 'open', '12345678958', '2026-10-17T10:00:00Z');
             INSERT INTO order_lines (id, order_id, menu_item_id, quantity, unit_price_cents,
                                      vat_code, name, created_at)
                VALUES (1, 1, 1, 2, 650, 'A', 'Sake', '2026-10-17T10:00:00Z');",
        )
        .unwrap();
        // Both columns start empty and are plain editable text.
        let read = |conn: &Connection| -> (Option<String>, Option<String>) {
            conn.query_row(
                "SELECT kitchen_note, kitchen_note_printed FROM order_lines WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(read(&conn), (None, None));
        conn.execute(
            "UPDATE order_lines SET kitchen_note = 'sans wasabi' WHERE id = 1",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE order_lines SET kitchen_note_printed = kitchen_note WHERE id = 1",
            [],
        )
        .unwrap();
        assert_eq!(
            read(&conn),
            (Some("sans wasabi".into()), Some("sans wasabi".into()))
        );
        // The journal never carries a note.
        let journal_columns: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('order_entries')")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(!journal_columns.iter().any(|c| c.contains("note")));
    }

    /// The invoicing block starts at 40 and is in every build (V11-D2).
    #[test]
    fn the_invoicing_migrations_are_40_to_42_and_in_every_build() {
        let block: Vec<(i64, &str)> = INVOICING_MIGRATIONS
            .iter()
            .map(|m| (m.version, m.name))
            .collect();
        assert_eq!(
            block,
            vec![(40, "invoicing"), (41, "sold-out"), (42, "menu-editor")]
        );
        assert!(all_versions().contains(&40));
        assert!(INVOICING_MIGRATIONS.iter().all(|m| m.version >= 40));
    }

    fn columns(conn: &Connection, table: &str) -> Vec<String> {
        let mut stmt = conn
            .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn v42_menu_change_log_is_append_only_and_checks_its_columns() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        let cols = columns(&conn, "menu_change_log");
        for c in [
            "entity_type",
            "entity_id",
            "action",
            "before_json",
            "after_json",
            "changed_by",
            "changed_at",
        ] {
            assert!(cols.contains(&c.to_string()), "menu_change_log lacks {c}");
        }
        conn.execute(
            "INSERT INTO menu_change_log (entity_type, entity_id, action, after_json, changed_by)
             VALUES ('product', 1, 'create', '{}', '00000000029')",
            [],
        )
        .unwrap();
        for bad in [
            "INSERT INTO menu_change_log (entity_type, entity_id, action, after_json, changed_by)
             VALUES ('bogus', 1, 'create', '{}', 'x')",
            "INSERT INTO menu_change_log (entity_type, entity_id, action, after_json, changed_by)
             VALUES ('product', 1, 'delete', '{}', 'x')",
        ] {
            assert!(conn.execute(bad, []).is_err(), "{bad}");
        }
        for sql in [
            "UPDATE menu_change_log SET action = 'update'",
            "DELETE FROM menu_change_log",
        ] {
            let err = conn.execute(sql, []).unwrap_err().to_string();
            assert!(err.contains("append-only"), "{sql}: {err}");
        }
    }

    #[test]
    fn v41_creates_the_sold_out_tables() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        for (table, expected) in [
            (
                "menu_item_sold_out",
                vec!["menu_item_id", "until", "set_by", "set_at"],
            ),
            (
                "sold_out_log",
                vec!["menu_item_id", "action", "until", "by", "at"],
            ),
            (
                "hubrise_inventory_sync",
                vec![
                    "menu_item_id",
                    "sku_ref",
                    "dirty",
                    "version",
                    "attempts",
                    "next_attempt_at",
                    "last_attempt_at",
                    "parked_at",
                    "error_msg",
                    "synced_at",
                ],
            ),
        ] {
            let cols = columns(&conn, table);
            for c in expected {
                assert!(cols.contains(&c.to_string()), "{table} lacks {c}");
            }
        }
    }

    #[test]
    fn v41_sold_out_log_is_append_only_and_checks_its_action() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute("INSERT INTO categories (id, sort_order) VALUES (1, 0)", [])
            .unwrap();
        conn.execute(
            "INSERT INTO menu_items (id, category_id, price_cents, vat_code) VALUES (1, 1, 100, 'B')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sold_out_log (menu_item_id, action, by) VALUES (1, 'set', '00000000029')",
            [],
        )
        .unwrap();
        assert!(
            conn.execute(
                "INSERT INTO sold_out_log (menu_item_id, action) VALUES (1, 'bogus')",
                [],
            )
            .is_err()
        );
        for sql in [
            "UPDATE sold_out_log SET action = 'clear'",
            "DELETE FROM sold_out_log",
        ] {
            let err = conn.execute(sql, []).unwrap_err().to_string();
            assert!(err.contains("append-only"), "{sql}: {err}");
        }
    }

    #[test]
    fn v40_creates_the_invoicing_tables_and_queue_columns() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        for (table, expected) in [
            (
                "b2b_customers",
                vec!["vat_number", "peppol_status", "peppol_checked_at"],
            ),
            (
                "invoices",
                vec![
                    "invoice_seq",
                    "invoice_no",
                    "fiscal_event_id",
                    "customer_json",
                    "vat_json",
                ],
            ),
            (
                "invoice_sales",
                vec!["invoice_id", "sale_fiscal_event_id", "position"],
            ),
            (
                "peppol_deliveries",
                vec![
                    "ubl_xml",
                    "customer_endpoint_id",
                    "status",
                    "attempts",
                    "next_attempt_at",
                    "last_attempt_at",
                    "parked_at",
                    "lookup_status",
                ],
            ),
            (
                "peppol_delivery_log",
                vec![
                    "delivery_id",
                    "attempt",
                    "outcome",
                    "http_status",
                    "detail",
                    "at",
                ],
            ),
        ] {
            let cols = columns(&conn, table);
            for c in expected {
                assert!(cols.contains(&c.to_string()), "{table} lacks {c}");
            }
        }
        let view: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='view' AND name='v_invoice_journal'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(view, 1);
    }

    fn seed_event(conn: &Connection, seq: i64, event_type: &str) -> i64 {
        conn.execute(
            "INSERT INTO fiscal_events (event_type, sequence_number, pos_id, terminal_id, user_insz, event_data_json, fdm_id, event_label, fdm_datetime)
             VALUES (?, ?, 'P', 'T1', '00000000029', '{}', 'FDM1', ?, '2026-10-17T10:00:00')",
            rusqlite::params![event_type, seq, event_type],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    #[test]
    fn v40_invoice_tables_are_append_only_and_a_sale_is_invoiced_once() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        let sale1 = seed_event(&conn, 1, "N");
        let sale2 = seed_event(&conn, 2, "N");
        let inv1 = seed_event(&conn, 3, "I");
        let inv2 = seed_event(&conn, 4, "I");
        let insert_invoice = |seq: i64, no: &str, event: i64| {
            conn.execute(
                "INSERT INTO invoices (invoice_seq, invoice_no, fiscal_event_id, customer_json, issue_date, total_cents, vat_json, created_by)
                 VALUES (?, ?, ?, '{\"vat_number\":\"BE0308357159\",\"name\":\"ACME\"}', '2026-10-17', 1210, '{\"B\":{\"base\":1000,\"vat\":210,\"total\":1210}}', '00000000029')",
                rusqlite::params![seq, no, event],
            )
        };
        insert_invoice(1, "20260001", inv1).unwrap();
        // Invoice number and sequence are unique.
        assert!(insert_invoice(1, "20260002", inv2).is_err());
        assert!(insert_invoice(2, "20260001", inv2).is_err());
        insert_invoice(2, "20260002", inv2).unwrap();

        conn.execute("INSERT INTO invoice_sales VALUES (1, ?, 1)", [sale1])
            .unwrap();
        // The same sale cannot be on a second invoice.
        assert!(
            conn.execute("INSERT INTO invoice_sales VALUES (2, ?, 1)", [sale1])
                .is_err()
        );
        conn.execute("INSERT INTO invoice_sales VALUES (2, ?, 1)", [sale2])
            .unwrap();

        for sql in [
            "UPDATE invoices SET total_cents = 1",
            "DELETE FROM invoices",
            "UPDATE invoice_sales SET position = 9",
            "DELETE FROM invoice_sales",
        ] {
            let err = conn.execute(sql, []).unwrap_err().to_string();
            assert!(err.contains("append-only"), "{sql}: {err}");
        }

        // The journal reads the invoice, the base per rate and the I event.
        let (no, vat, base_b, fdm): (String, String, i64, String) = conn
            .query_row(
                "SELECT invoice_no, customer_vat_number, base_b_cents, fdm_id FROM v_invoice_journal ORDER BY invoice_no LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            (no.as_str(), vat.as_str(), base_b, fdm.as_str()),
            ("20260001", "BE0308357159", 1000, "FDM1")
        );
    }

    #[test]
    fn v40_delivery_log_is_append_only() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute(
            "INSERT INTO peppol_deliveries (invoice_no, customer_endpoint_id, ap_vendor, ubl_xml)
             VALUES ('20260001', '0208:0308357159', 'logging', '<x/>')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO peppol_delivery_log (delivery_id, attempt, outcome) VALUES (1, 1, 'accepted')",
            [],
        )
        .unwrap();
        // The queue row moves on; the log does not.
        conn.execute(
            "UPDATE peppol_deliveries SET status='accepted', attempts=1",
            [],
        )
        .unwrap();
        assert!(
            conn.execute("UPDATE peppol_delivery_log SET outcome='x'", [])
                .is_err()
        );
        assert!(conn.execute("DELETE FROM peppol_delivery_log", []).is_err());
        // Lookup status is bounded.
        assert!(
            conn.execute("UPDATE peppol_deliveries SET lookup_status='maybe'", [])
                .is_err()
        );
    }

    /// The owner features are migrations 60 to 63, in every build
    /// (60 owner settings and alerts, 61 allergens, 62 courses, 63 gift vouchers).
    #[test]
    fn the_owner_migrations_are_60_to_63_and_in_every_build() {
        let owner: Vec<(i64, &str)> = OWNER_MIGRATIONS
            .iter()
            .map(|m| (m.version, m.name))
            .collect();
        assert_eq!(
            owner,
            vec![
                (60, "owner-settings-alerts"),
                (61, "allergens"),
                (62, "courses"),
                (63, "gift-vouchers")
            ]
        );
        for (version, _) in &owner {
            assert!(all_versions().contains(version), "{version}");
            assert!((60..=63).contains(version), "{version}");
        }
    }

    #[test]
    fn migration_60_makes_the_settings_and_the_alert_log_append_only() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute(
            "INSERT INTO owner_settings_log (key, value_json) VALUES ('alerts', '{}')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO owner_alert_log (kind, transition, outcome) VALUES ('fdm', 'raised', 'sent')",
            [],
        )
        .unwrap();
        for sql in [
            "UPDATE owner_settings_log SET key = 'x'",
            "DELETE FROM owner_settings_log",
            "UPDATE owner_alert_log SET detail = 'x'",
            "DELETE FROM owner_alert_log",
        ] {
            assert!(conn.execute(sql, []).is_err(), "{sql}");
        }
    }

    #[test]
    fn migration_60_checks_the_alert_log_values() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        let insert = |kind: &str, transition: &str, outcome: &str| {
            conn.execute(
                "INSERT INTO owner_alert_log (kind, transition, outcome) VALUES (?1, ?2, ?3)",
                rusqlite::params![kind, transition, outcome],
            )
        };
        assert!(insert("fdm", "raised", "sent").is_ok());
        assert!(insert("test", "test", "failed").is_ok());
        assert!(insert("online_waiting", "reminder", "suppressed").is_ok());
        assert!(insert("nope", "raised", "sent").is_err());
        assert!(insert("fdm", "nope", "sent").is_err());
        assert!(insert("fdm", "raised", "nope").is_err());
    }

    #[test]
    fn migration_61_checks_the_allergens_and_logs_append_only() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO categories (id, sort_order) VALUES (1, 0);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code) VALUES (1, 1, 100, 'B');",
        )
        .unwrap();
        let insert = |allergen: &str, level: &str| {
            conn.execute(
                "INSERT OR REPLACE INTO menu_item_allergens (menu_item_id, allergen, level)
                 VALUES (1, ?1, ?2)",
                rusqlite::params![allergen, level],
            )
        };
        assert!(insert("gluten", "contains").is_ok());
        assert!(insert("molluscs", "may_contain").is_ok());
        assert!(insert("pollen", "contains").is_err());
        assert!(insert("milk", "maybe").is_err());
        assert!(
            conn.execute(
                "INSERT INTO allergen_declarations (entity_type, entity_id, source)
                 VALUES ('menu_item', 1, 'nowhere')",
                [],
            )
            .is_err()
        );
        conn.execute(
            "INSERT INTO allergen_change_log (entity_type, entity_id, before_json, after_json, source)
             VALUES ('menu_item', 1, '{}', '{}', 'local')",
            [],
        )
        .unwrap();
        for sql in [
            "UPDATE allergen_change_log SET source = 'catalog'",
            "DELETE FROM allergen_change_log",
        ] {
            assert!(conn.execute(sql, []).is_err(), "{sql}");
        }
    }

    #[test]
    fn migration_62_checks_the_courses_and_backfills_the_printed_entries() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO orders (id, table_number, order_type, status, user_insz, created_at)
                 VALUES (1, 4, 'dine_in', 'open', '00000000029', '2026-10-17T10:00:00Z');
             INSERT INTO categories (id, sort_order) VALUES (1, 0);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code) VALUES (1, 1, 100, 'B');
             INSERT INTO order_entries (id, order_id, line_id, menu_item_id, quantity, unit_price_cents,
                                        vat_code, name, department_id, department_name, kind, created_at)
                 VALUES (1, 1, 1, 1, 1, 100, 'B', 'x', 'd', 'd', 'entry', '2026-10-17T10:00:00Z'),
                        (2, 1, 2, 1, 1, 100, 'B', 'x', 'd', 'd', 'entry', '2026-10-17T10:00:00Z');",
        )
        .unwrap();
        let line = |course: i64| {
            conn.execute(
                "INSERT OR REPLACE INTO order_line_courses (line_id, order_id, course) VALUES (1, 1, ?1)",
                [course],
            )
        };
        assert!(line(0).is_ok() && line(3).is_ok());
        assert!(line(4).is_err() && line(-1).is_err());
        let release = |course: i64| {
            conn.execute(
                "INSERT INTO order_course_releases (order_id, course) VALUES (1, ?1)",
                [course],
            )
        };
        assert!(release(2).is_ok());
        // One release per course, and course 0 is never released.
        assert!(release(2).is_err() && release(0).is_err());
        let slip = |entry: i64, kind: &str| {
            conn.execute(
                "INSERT INTO kitchen_slip_entries (entry_id, course, slip) VALUES (?1, 1, ?2)",
                rusqlite::params![entry, kind],
            )
        };
        assert!(slip(1, "release").is_ok());
        assert!(slip(1, "release").is_err());
        assert!(slip(2, "nowhere").is_err());
        assert!(slip(9, "sale").is_err());
        // A line removed from the order keeps its course row (a held
        // correction is netted at release).
        conn.execute("DELETE FROM order_lines", []).unwrap();
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM order_line_courses", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }

    #[test]
    fn migration_62_backfills_only_the_entries_a_signed_event_sent() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO orders (id, table_number, order_type, status, user_insz, created_at)
                 VALUES (1, 4, 'dine_in', 'open', '00000000029', '2026-10-17T10:00:00Z');
             INSERT INTO categories (id, sort_order) VALUES (1, 0);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code) VALUES (1, 1, 100, 'B');",
        )
        .unwrap();
        let event: i64 = {
            conn.execute_batch(
                "INSERT INTO fiscal_events (event_type, sequence_number, order_id, pos_id, terminal_id, user_insz, event_data_json)
                 VALUES ('P', 1, 1, 'pos', 'term', '00000000029', '{}');",
            )
            .unwrap();
            conn.last_insert_rowid()
        };
        conn.execute(
            "INSERT INTO order_entries (id, order_id, line_id, menu_item_id, quantity, unit_price_cents,
                                        vat_code, name, department_id, department_name, kind, created_at, sent_event_id)
             VALUES (1, 1, 1, 1, 1, 100, 'B', 'x', 'd', 'd', 'entry', '2026-10-17T10:00:00Z', ?1),
                    (2, 1, 2, 1, 1, 100, 'B', 'x', 'd', 'd', 'entry', '2026-10-17T10:00:00Z', NULL)",
            [event],
        )
        .unwrap();
        // The migration's statement, run again over the existing rows.
        conn.execute_batch(
            "INSERT OR IGNORE INTO kitchen_slip_entries (entry_id, course, slip)
                SELECT id, 0, 'immediate' FROM order_entries WHERE sent_event_id IS NOT NULL;",
        )
        .unwrap();
        let ids: Vec<i64> = conn
            .prepare("SELECT entry_id FROM kitchen_slip_entries ORDER BY entry_id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(ids, vec![1]);
    }

    #[test]
    fn migration_63_creates_the_gift_voucher_system_rows_and_append_only_tables() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        let category: (i64, i64) = conn
            .query_row(
                "SELECT id, active FROM categories WHERE external_id = 'pili:system'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(category.1, 0, "never on the grid");
        let item: (i64, i64, String, String, String, i64, i64, i64) = conn
            .query_row(
                "SELECT category_id, active, vat_code, vat_code_takeaway, vat_category,
                        kitchen_printer, open_price, price_cents
                 FROM menu_items WHERE external_id = 'pili:gift-voucher'",
                [],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(
            item,
            (
                category.0,
                0,
                "X".into(),
                "X".into(),
                "out_of_scope".into(),
                0,
                1,
                0
            )
        );
        // Names in the four languages.
        let names: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM translations t JOIN menu_items m ON m.id = t.entity_id
                 WHERE t.entity_type = 'menu_item' AND t.field = 'name'
                   AND m.external_id = 'pili:gift-voucher'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(names, 4);
        // Running it again changes nothing (reseed repair).
        conn.execute_batch(crate::schema_owner::MIGRATION_063_GIFT_VOUCHERS)
            .unwrap();
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM menu_items WHERE external_id = 'pili:gift-voucher'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
        for table in [
            "gift_vouchers",
            "gift_voucher_movements",
            "gift_voucher_prints",
        ] {
            let triggers: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger' AND tbl_name = ?1
                       AND name IN (?1 || '_no_update', ?1 || '_no_delete')",
                    [table],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(triggers, 2, "{table}: no update, no delete");
        }
    }

    /// P26: purged personal data does not stay in the free pages of the file.
    #[test]
    fn deleted_data_is_overwritten() {
        let dir = std::env::temp_dir().join(format!("pili-secure-delete-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pos.db");
        let _ = std::fs::remove_file(&path);
        let conn = Connection::open(&path).unwrap();
        run_migrations(&conn).unwrap();
        let on: i64 = conn
            .query_row("PRAGMA secure_delete", [], |r| r.get(0))
            .unwrap();
        assert_eq!(on, 1);
        conn.execute_batch(
            "CREATE TABLE scratch (v TEXT);
             INSERT INTO scratch VALUES ('purged-mail-9f3a@example.invalid');
             DELETE FROM scratch;
             PRAGMA wal_checkpoint(TRUNCATE);",
        )
        .unwrap();
        drop(conn);
        let bytes = std::fs::read(&path).unwrap();
        let needle = b"purged-mail-9f3a@example.invalid";
        assert!(!bytes.windows(needle.len()).any(|w| w == needle));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn commits_are_synchronous_full() {
        let path = std::env::temp_dir().join(format!("pos-db-sync-{}.db", std::process::id()));
        let conn = Connection::open(&path).unwrap();
        run_migrations(&conn).unwrap();
        let mode: i64 = conn
            .query_row("PRAGMA synchronous", [], |r| r.get(0))
            .unwrap();
        drop(conn);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
        assert_eq!(mode, 2, "FULL");
    }

    #[test]
    fn migration_80_fixes_the_weight_and_keeps_the_proof_append_only() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        run_migrations(&conn).unwrap();
        let applied: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM _migrations_applied WHERE version = 80",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(applied, 1);

        // A tare out of the scale's range is refused by the table too.
        conn.execute_batch(
            "INSERT INTO categories (id, sort_order) VALUES (1, 0);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code)
                VALUES (1, 1, 4500, 'B');",
        )
        .unwrap();
        let sold_by_weight: i64 = conn
            .query_row("SELECT sold_by_weight FROM menu_items", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sold_by_weight, 0);
        assert!(
            conn.execute("UPDATE menu_items SET scale_tare_grams = 10000", [])
                .is_err()
        );

        conn.execute_batch(
            "INSERT INTO orders (id, table_number, order_type, status, user_insz, created_at)
                VALUES (1, 1, 'dine_in', 'open', '12345678958', '2026-10-17T10:00:00Z');",
        )
        .unwrap();
        crate::queries::scale::record_weighing(
            &conn,
            &crate::queries::scale::NewWeighing {
                line_id: 1,
                order_id: 1,
                weight_grams: 278,
                unit_price_cents: 4500,
                amount_cents: 1251,
                tare_grams: None,
                operator_insz: "75061189702",
            },
        )
        .unwrap();
        crate::queries::scale::record_check(&conn, "passed", None).unwrap();
        assert_eq!(
            crate::queries::scale::last_check_verdict(&conn)
                .unwrap()
                .as_deref(),
            Some("passed"),
        );
        for statement in [
            "UPDATE scale_weighings SET weight_grams = 1",
            "DELETE FROM scale_weighings",
            "UPDATE scale_check_log SET detail = 'x'",
            "DELETE FROM scale_check_log",
        ] {
            let err = conn.execute(statement, []).unwrap_err().to_string();
            assert!(err.contains("append-only"), "{statement}: {err}");
        }
        assert!(
            conn.execute("INSERT INTO scale_check_log (event) VALUES ('other')", [])
                .is_err()
        );

        // The alert log takes the scale and stays append-only.
        conn.execute(
            "INSERT INTO owner_alert_log (kind, transition, outcome)
             VALUES ('scale', 'raised', 'sent')",
            [],
        )
        .unwrap();
        for statement in [
            "UPDATE owner_alert_log SET detail = 'x'",
            "DELETE FROM owner_alert_log",
        ] {
            let err = conn.execute(statement, []).unwrap_err().to_string();
            assert!(err.contains("append-only"), "{statement}: {err}");
        }
    }

    #[test]
    fn migration_80_keeps_the_rows_of_the_alert_log() {
        let conn = Connection::open_in_memory().unwrap();
        let (before, from_80): (Vec<_>, Vec<_>) =
            registry().into_iter().partition(|m| m.version < 80);
        for m in &before {
            conn.execute_batch(m.sql).unwrap();
        }
        conn.execute(
            "INSERT INTO owner_alert_log (id, kind, transition, detail, outcome, http_status)
             VALUES (41, 'terminal', 'raised', 'x=1', 'failed', 502)",
            [],
        )
        .unwrap();
        for m in &from_80 {
            conn.execute_batch(m.sql).unwrap();
        }
        let kept: (i64, String, String, String, i64) = conn
            .query_row(
                "SELECT id, kind, detail, outcome, http_status FROM owner_alert_log",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(
            kept,
            (41, "terminal".into(), "x=1".into(), "failed".into(), 502)
        );
        let leftovers: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = 'owner_alert_log_before_scale'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(leftovers, 0);
    }

    #[cfg(feature = "hubrise")]
    #[test]
    fn hubrise_migrations_start_at_20() {
        assert!(HUBRISE_MIGRATIONS.iter().all(|m| m.version >= 20));
    }

    #[cfg(feature = "catalog-sync")]
    #[test]
    fn the_catalog_migrations_are_21_and_26() {
        let versions: Vec<i64> = CATALOG_MIGRATIONS.iter().map(|m| m.version).collect();
        assert_eq!(versions, vec![21, 26]);
        assert!(all_versions().contains(&21));
        assert!(all_versions().contains(&26));
    }

    #[test]
    fn a_version_applied_under_another_name_is_refused() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute(
            "UPDATE _migrations_applied SET name = 'something-else' WHERE version = 9",
            [],
        )
        .unwrap();
        let err = run_migrations(&conn).unwrap_err().to_string();
        assert!(err.contains("migration 9"), "{err}");
    }

    /// P22: a database a newer build migrated is refused, unless explicitly overridden
    /// (this test used to say such a version was left alone).
    #[test]
    fn a_version_this_build_does_not_know_is_refused_unless_overridden() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute(
            "INSERT INTO _migrations_applied (version, name) VALUES (999, 'from-a-later-build')",
            [],
        )
        .unwrap();
        let err = run_migrations(&conn).unwrap_err().to_string();
        assert!(err.contains("migration 999"), "{err}");
        assert!(err.contains("newer build"), "{err}");
        run_migrations_with(
            &conn,
            MigrateOptions {
                allow_unknown_versions: true,
            },
        )
        .unwrap();
        assert_eq!(
            unknown_applied_versions(&conn).unwrap(),
            vec![(999, "from-a-later-build".to_string())]
        );
    }

    /// P22: the gated versions are known by name in every build, so a build without the
    /// feature opens a database of a build with it; a gated version under another name is
    /// still refused.
    #[test]
    fn a_gated_version_is_not_a_newer_build() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        for (version, name) in GATED_VERSIONS {
            conn.execute(
                "INSERT OR IGNORE INTO _migrations_applied (version, name) VALUES (?1, ?2)",
                rusqlite::params![version, name],
            )
            .unwrap();
        }
        run_migrations(&conn).unwrap();
        conn.execute(
            "UPDATE _migrations_applied SET name = 'other' WHERE version = 102",
            [],
        )
        .unwrap();
        assert!(run_migrations(&conn).is_err());
    }

    /// P22: `GATED_VERSIONS` lists exactly the versions of the gated slices.
    #[cfg(feature = "hubrise")]
    #[test]
    fn the_gated_versions_are_the_feature_slices() {
        let mut gated: Vec<(i64, &str)> = HUBRISE_MIGRATIONS
            .iter()
            .chain(INTEGRITY_HUBRISE_MIGRATIONS)
            .chain(CATALOG_MIGRATIONS)
            .map(|m| (m.version, m.name))
            .collect();
        gated.sort_unstable();
        assert_eq!(gated, GATED_VERSIONS.to_vec());
    }

    /// P22: a database migrated without the gated lanes (a build without the feature, with
    /// rows) gets them afterwards, after versions above theirs, and keeps its rows.
    #[cfg(feature = "hubrise")]
    #[test]
    fn the_gated_lanes_apply_after_the_later_ungated_ones() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE _migrations_applied (
                 version INTEGER PRIMARY KEY, name TEXT NOT NULL,
                 applied_at TEXT NOT NULL DEFAULT (datetime('now')));",
        )
        .unwrap();
        let gated: Vec<i64> = GATED_VERSIONS.iter().map(|(v, _)| *v).collect();
        for m in registry().iter().filter(|m| !gated.contains(&m.version)) {
            apply_one(&conn, m.version, m.name, m.sql).unwrap();
        }
        seed_rows(&conn);
        run_migrations(&conn).unwrap();
        assert_eq!(applied_versions(&conn).unwrap(), all_versions());
        assert_rows_kept(&conn);
    }

    /// P22: an older database with rows (stopped at the gift vouchers, 63) upgrades to the
    /// end and keeps them.
    #[test]
    fn an_old_database_with_rows_upgrades_to_the_end() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE _migrations_applied (
                 version INTEGER PRIMARY KEY, name TEXT NOT NULL,
                 applied_at TEXT NOT NULL DEFAULT (datetime('now')));",
        )
        .unwrap();
        for m in registry().iter().filter(|m| m.version <= 63) {
            apply_one(&conn, m.version, m.name, m.sql).unwrap();
        }
        seed_rows(&conn);
        run_migrations(&conn).unwrap();
        assert_eq!(applied_versions(&conn).unwrap(), all_versions());
        assert_rows_kept(&conn);
    }

    /// A user, an order with a line and a signed event, as a till in service has.
    fn seed_rows(conn: &Connection) {
        conn.execute_batch(
            "INSERT INTO users (insz, name, role) VALUES ('85073100125', 'Li', 'admin');
             INSERT INTO categories (id) VALUES (1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code)
                 VALUES (1, 1, 450, 'B');
             INSERT INTO orders (id, table_number, order_type, user_insz)
                 VALUES (1, 4, 'dine_in', '85073100125');
             INSERT INTO order_lines (order_id, menu_item_id, unit_price_cents, vat_code, name)
                 VALUES (1, 1, 450, 'B', 'Maki');
             INSERT INTO fiscal_events (event_type, sequence_number, order_id, pos_id,
                 terminal_id, user_insz, event_data_json)
                 VALUES ('P', 1, 1, 'CPOS0031234567', 'T1', '85073100125',
                         '{\"posFiscalTicketNo\":1}');",
        )
        .unwrap();
    }

    fn assert_rows_kept(conn: &Connection) {
        for (table, expected) in [("users", 1), ("order_lines", 1), ("fiscal_events", 1)] {
            let n: i64 = conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, expected, "{table}");
        }
    }

    #[test]
    fn fresh_db_runs_all_migrations() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();

        let applied = applied_versions(&conn).unwrap();
        assert_eq!(applied, all_versions());

        // Running again is a no-op.
        run_migrations(&conn).unwrap();
        let applied_again = applied_versions(&conn).unwrap();
        assert_eq!(applied_again, all_versions());
    }

    #[test]
    fn legacy_db_backfilled_to_v1() {
        let conn = Connection::open_in_memory().unwrap();
        // Simulate a database created by the pre-versioning runner:
        // raw schema applied, no _migrations_applied table.
        conn.execute_batch(SCHEMA_SQL).unwrap();
        run_migrations(&conn).unwrap();

        // v1 is stamped, later migrations run on top of it.
        let applied = applied_versions(&conn).unwrap();
        assert_eq!(applied, all_versions());

        let stamp: String = conn
            .query_row(
                "SELECT name FROM _migrations_applied WHERE version=1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(stamp.contains("backfilled"));
    }

    /// P21: the repair is the table of migration 1, word for word.
    #[test]
    fn the_peppol_repair_is_the_table_of_migration_1() {
        let compact = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(compact(SCHEMA_SQL).contains(&compact(PEPPOL_DELIVERIES_V1)));
    }

    /// P21: a legacy database stamped "backfilled" whose schema predates `peppol_deliveries`
    /// still migrates: migration 40 gets the table first, the data is kept.
    #[test]
    fn a_legacy_database_without_peppol_deliveries_still_migrates() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA_SQL).unwrap();
        conn.execute_batch(
            "DROP INDEX idx_peppol_deliveries_invoice; DROP TABLE peppol_deliveries;
             INSERT INTO users (insz, name, role) VALUES ('85073100125', 'Li', 'admin');",
        )
        .unwrap();
        run_migrations(&conn).unwrap();
        assert_eq!(applied_versions(&conn).unwrap(), all_versions());
        let cols = columns(&conn, "peppol_deliveries");
        for col in ["invoice_no", "ubl_xml", "attempts", "lookup_status"] {
            assert!(cols.iter().any(|c| c == col), "{col} missing: {cols:?}");
        }
        let users: i64 = conn
            .query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
            .unwrap();
        assert_eq!(users, 1);
    }

    /// P21: the same with version 1 recorded under its own name, by a runner that ran the
    /// older `SCHEMA_SQL`.
    #[test]
    fn a_v1_database_from_before_the_peppol_table_still_migrates() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE _migrations_applied (
                 version INTEGER PRIMARY KEY, name TEXT NOT NULL,
                 applied_at TEXT NOT NULL DEFAULT (datetime('now')));",
        )
        .unwrap();
        apply_one(&conn, 1, "initial-schema", SCHEMA_SQL).unwrap();
        conn.execute_batch(
            "DROP INDEX idx_peppol_deliveries_invoice; DROP TABLE peppol_deliveries;",
        )
        .unwrap();
        run_migrations(&conn).unwrap();
        assert_eq!(applied_versions(&conn).unwrap(), all_versions());
        assert!(table_exists(&conn, "peppol_deliveries").unwrap());
    }

    #[test]
    fn v2_adds_the_catalogue_fiscal_columns() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        let columns = |table: &str| -> Vec<String> {
            let mut stmt = conn
                .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
                .unwrap();
            stmt.query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };
        let items = columns("menu_items");
        assert!(items.contains(&"vat_code_takeaway".to_string()));
        assert!(items.contains(&"open_price".to_string()));
        let lines = columns("order_lines");
        assert!(lines.contains(&"department_id".to_string()));
        assert!(lines.contains(&"department_name".to_string()));
    }

    #[test]
    fn migrating_an_already_v2_db_adds_the_later_migrations() {
        // A DB that already has v1+v2 applied (e.g. upgraded before v3
        // shipped) must pick up v3 onwards on the next run without re-running
        // v1/v2 - and without needing a full fresh DB.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA_SQL).unwrap();
        conn.execute_batch(MIGRATION_002_CATALOGUE_FISCAL_FIELDS)
            .unwrap();
        conn.execute(
            "CREATE TABLE _migrations_applied (
                version INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                applied_at TEXT NOT NULL DEFAULT (datetime('now'))
             )",
            [],
        )
        .unwrap();
        conn.execute_batch(
            "INSERT INTO _migrations_applied (version, name) VALUES
                (1, 'initial-schema'), (2, 'catalogue-fiscal-fields');",
        )
        .unwrap();

        run_migrations(&conn).unwrap();
        assert_eq!(applied_versions(&conn).unwrap(), all_versions());

        // The v4 triggers are actually present after this incremental path.
        conn.execute(
            "INSERT INTO fiscal_events (event_type, sequence_number, pos_id, terminal_id, user_insz, event_data_json)
             VALUES ('N', 1, 'P', 'T1', '00000000029', '{}')",
            [],
        )
        .unwrap();
        assert!(conn.execute("DELETE FROM fiscal_events", []).is_err());
    }

    #[test]
    fn v5_creates_ticket_deliveries_with_correct_columns() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        let mut stmt = conn
            .prepare("SELECT name FROM pragma_table_info('ticket_deliveries')")
            .unwrap();
        let columns: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for expected in [
            "id",
            "fiscal_event_id",
            "medium",
            "recipient",
            "recipient_hint",
            "ticket_text",
            "verification_url",
            "status",
            "attempts",
            "next_attempt_at",
            "provider_message_id",
            "last_error",
            "fallback_printed",
            "created_at",
            "updated_at",
        ] {
            assert!(
                columns.contains(&expected.to_string()),
                "missing {expected}"
            );
        }
    }

    #[test]
    fn migration_versions_are_strictly_monotonic() {
        let mut prev = 0;
        for m in &registry() {
            assert!(
                m.version > prev,
                "migration versions must be strictly increasing; \
                 got {prev} then {}",
                m.version
            );
            prev = m.version;
        }
    }

    /// Migration 94 hands the menu back to the POS and drops the old
    /// `HubRise` token, on an installation that had both.
    #[cfg(feature = "hubrise")]
    #[test]
    fn migration_94_releases_the_hubrise_menu_and_forgets_the_token() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO hubrise_connection (id, access_token, account_id, account_name,
                 location_id, location_name, catalog_id, scope, base_url)
             VALUES (1, 'secret', 'a', 'A', 'l', 'L', 'c', 's', 'https://x');
             INSERT INTO catalog_sync_state (source, manages_menu, hash, catalog_json)
             VALUES ('hubrise', 1, 'h', '{}'), ('other', 1, 'h2', '{}');
             -- Back to the table as it was before 94, so its SQL runs again.
             ALTER TABLE webshop_orders DROP COLUMN fiscal_reference;",
        )
        .unwrap();
        conn.execute_batch(crate::schema_hubrise::MIGRATION_094_PILI_API)
            .unwrap();
        conn.query_row(
            "SELECT fiscal_reference FROM webshop_orders LIMIT 1",
            [],
            |_| Ok(()),
        )
        .optional()
        .expect("94 adds webshop_orders.fiscal_reference");
        let tokens: i64 = conn
            .query_row("SELECT COUNT(*) FROM hubrise_connection", [], |r| r.get(0))
            .unwrap();
        assert_eq!(tokens, 0);
        let (managed, hash): (i64, Option<String>) = conn
            .query_row(
                "SELECT manages_menu, hash FROM catalog_sync_state WHERE source = 'hubrise'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((managed, hash), (0, None));
        let other: i64 = conn
            .query_row(
                "SELECT manages_menu FROM catalog_sync_state WHERE source = 'other'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(other, 1, "another source is left alone");
    }
}
