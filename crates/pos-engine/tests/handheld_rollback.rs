//! A till that used the waiter handhelds goes back to a build without them:
//! the database opens, nothing of the handhelds is lost, and the till signs
//! as itself. Run in both builds; the one without the feature `handheld` is
//! the point, the other keeps the fixture equal to the real tables.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::sync::Arc;

use pos_core::config::PosConfig;
use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::eft::{ManualEftOutcome, do_eft_check, do_eft_resolve_by_hand};
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};
use pos_engine::engine::{ConfigSource, Engine, EngineConfig, EnginePaths, EngineTimers};
use pos_engine_testkit::{LossyFdm, TestApp};

const MANAGER: &str = "12345678958";
const PIN: &str = "4711";
const HANDHELD_TABLES: &str = include_str!("handheld_golden/handheld_tables.sql");

fn open(dir: &std::path::Path, config: &PosConfig) -> Engine {
    let engine = Engine::open(EngineConfig {
        paths: EnginePaths::under(dir.to_path_buf()),
        config: ConfigSource::DevelopmentDefaults,
        events: Arc::new(pos_engine::events::NullSink),
        timers: EngineTimers::default(),
        identity: pos_engine::SoftwareIdentity::new("pili-pos/1.0.0").unwrap(),
        http_tls: pos_engine::HttpTls::Platform,
        device_id_override: None,
        support_program: None,
        allow_newer_db: false,
    })
    .expect("open the engine");
    engine.config.lock().unwrap().clone_from(config);
    let user = {
        let db = engine.db.lock().unwrap();
        db.execute(
            "INSERT INTO users (insz, name, role, active) VALUES (?1, 'Mia', 'admin', 1)
             ON CONFLICT(insz) DO UPDATE SET role = 'admin'",
            [MANAGER],
        )
        .unwrap();
        let hash = bcrypt::hash(PIN, 4).unwrap();
        pos_db::queries::users::set_pin_hash(&db, MANAGER, &hash).unwrap();
        pos_db::queries::users::get_user(&db, MANAGER)
            .unwrap()
            .unwrap()
    };
    assert_eq!(user.role, UserRole::Admin);
    *engine.session.lock().unwrap() = Some(user);
    engine
}

fn count(engine: &Engine, table: &str) -> i64 {
    let db = engine.db.lock().unwrap();
    db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[tokio::test]
async fn a_database_with_handhelds_opens_and_sells_in_every_build() {
    let fdm = LossyFdm::start().await;
    let mut config = TestApp::new().await.state.config.lock().unwrap().clone();
    config.fdm_url.clone_from(&fdm.url);
    let dir = tempfile::tempdir().unwrap();

    let engine = open(dir.path(), &config);
    engine
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT OR REPLACE INTO categories (id, sort_order, active) VALUES (901, 0, 1);
             INSERT OR REPLACE INTO menu_items (id, category_id, price_cents, vat_code, kitchen_printer, sort_order, active)
                VALUES (901, 901, 650, 'A', 1, 0, 1);
             INSERT OR REPLACE INTO translations (entity_type, entity_id, field, lang, value)
                VALUES ('menu_item', 901, 'name', 'fr', 'Saké');",
        )
        .unwrap();
    let order = do_create_order(
        &engine,
        CreateOrderInput {
            order_type: OrderType::DineIn,
            table_number: Some(5),
            user_insz: MANAGER.into(),
        },
    )
    .unwrap()
    .id;
    let line = AddOrderLineInput {
        order_id: order,
        menu_item_id: 901,
        quantity: 1,
        modifiers_json: None,
        unit_price_cents: None,
    };
    do_add_order_line(&engine, line).unwrap();
    engine
        .db
        .lock()
        .unwrap()
        .execute_batch(HANDHELD_TABLES)
        .unwrap();
    drop(engine);

    let engine = open(dir.path(), &config);
    let payment: i64 = {
        let db = engine.db.lock().unwrap();
        db.query_row("SELECT MAX(id) FROM eft_payments", [], |r| r.get(0))
            .unwrap()
    };
    // The card on the handheld: not known, not asked of the till's terminal
    // (there is none here: asking would fail), and it blocks the sale.
    let checked = do_eft_check(&engine, payment).await.unwrap();
    assert_eq!(checked.status, "unknown");
    let refused = do_checkout(&engine, order, CheckoutPaymentMethod::Cash).await;
    assert!(!refused.is_ok_and(|sale| sale.success));
    assert!(fdm.sent_op("signSale").is_empty());

    do_eft_resolve_by_hand(
        &engine,
        payment,
        ManualEftOutcome::Declined,
        "journal".into(),
        MANAGER.into(),
        PIN.into(),
    )
    .unwrap();
    let sale = do_checkout(&engine, order, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    let sent = fdm.sent_op("signSale");
    let body = String::from_utf8_lossy(sent[0].body.as_ref()).into_owned();
    assert!(!body.contains("V3H-SN"), "{body}");

    for table in [
        "handheld_devices",
        "handheld_requests",
        "handheld_payments",
        "handheld_settings",
        "handheld_schema",
    ] {
        assert_eq!(count(&engine, table), 1, "{table}");
    }
}

/// The fixture is what the feature really makes.
#[cfg(feature = "handheld")]
#[test]
fn the_fixture_has_the_real_tables() {
    let objects = |fill: &dyn Fn(&rusqlite::Connection)| -> Vec<(String, String)> {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        fill(&conn);
        let mut stmt = conn
            .prepare(
                "SELECT name, COALESCE(sql, '') FROM sqlite_master
                 WHERE name LIKE '%handheld%' ORDER BY name",
            )
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let tables = HANDHELD_TABLES
        .split("-- Rows of a till in use")
        .next()
        .unwrap();
    let real = objects(&|conn| pos_db::handheld::ensure_schema(conn).unwrap());
    assert!(real.len() > 6);
    assert_eq!(real, objects(&|conn| conn.execute_batch(tables).unwrap()));
}
