//! A till updated in the middle of a day: the database of an older build,
//! with a closed day, an open one and a sign request without its answer, is
//! opened by this build and goes on.
//!
//! `fixtures/day-migration-109.sql` is the day [`record_a_day`] made with the
//! build of commit f47f16d (migrations up to 109). To record another build's
//! day: check that build out, copy this file into its tests, then
//!
//! ```text
//! UPGRADE_DIR=/tmp/day cargo test -p pos-engine --test upgrade -- --ignored
//! sqlite3 /tmp/day/pos.db .dump > day-migration-N.sql
//! ```

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::path::Path;
use std::sync::Arc;

use pos_core::order::OrderType;
use pos_core::user::{User, UserRole};
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::copy::do_copy_ticket;
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};
use pos_engine::commands::refund::{RefundItem, do_refund_checkout};
use pos_engine::commands::report::{do_generate_x_report, do_generate_z_report};
use pos_engine::commands::tables::do_sign_table_order;
use pos_engine::{ConfigSource, Engine, EngineConfig, EnginePaths, EngineTimers};
use pos_engine_testkit::{Fate, LossyFdm};

const OPERATOR: &str = "12345678958";

fn open(dir: &Path, fdm_url: &str) -> Engine {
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
    {
        let mut config = engine.config.lock().unwrap();
        config.fdm_url = fdm_url.into();
        config.fdm_simulator = true;
        config.printer_address = None;
    }
    *engine.session.lock().unwrap() = Some(User {
        insz: OPERATOR.into(),
        name: "Test".into(),
        role: UserRole::Admin,
        active: true,
        has_pin: false,
        presence_only: false,
    });
    engine
}

fn order(engine: &Engine, table: Option<i32>, items: &[(i64, i32)]) -> i64 {
    let order = do_create_order(
        engine,
        CreateOrderInput {
            order_type: table.map_or(OrderType::Takeaway, |_| OrderType::DineIn),
            table_number: table,
            user_insz: OPERATOR.into(),
        },
    )
    .unwrap()
    .id;
    for &(menu_item_id, quantity) in items {
        do_add_order_line(
            engine,
            AddOrderLineInput {
                order_id: order,
                menu_item_id,
                quantity,
                modifiers_json: None,
                unit_price_cents: None,
            },
        )
        .unwrap();
    }
    order
}

async fn sell(engine: &Engine, order: i64, method: CheckoutPaymentMethod) -> i64 {
    let paid = do_checkout(engine, order, method).await.unwrap();
    assert!(paid.success, "{:?}", paid.error);
    paid.fiscal_event_id.unwrap()
}

async fn give_back(engine: &Engine, sale: i64, menu_item_id: i64) {
    let one = RefundItem {
        line_id: None,
        menu_item_id,
        quantity: 1,
    };
    let back = do_refund_checkout(engine, sale, vec![one], OPERATOR.into())
        .await
        .unwrap();
    assert!(back.success, "{:?}", back.error);
}

/// The day of the fixture: a closed day, then an open one with sales, a
/// refund, a table in progress, and a sale whose answer never came.
#[tokio::test]
#[ignore = "records the day of a build, see the head of this file"]
async fn record_a_day() {
    let dir = std::env::var("UPGRADE_DIR").unwrap();
    let fdm = LossyFdm::start().await;
    let engine = open(Path::new(&dir), &fdm.url);
    engine
        .db
        .lock()
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO users (insz, name, role, active) VALUES ('{OPERATOR}', 'Test', 'admin', 1);
             INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO menu_items
                (id, category_id, price_cents, vat_code, kitchen_printer, sort_order, active)
                VALUES (1, 1, 1200, 'B', 1, 0, 1), (2, 1, 450, 'A', 1, 1, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value) VALUES
                ('menu_item', 1, 'name', 'fr', 'Maki saumon'),
                ('menu_item', 2, 'name', 'fr', 'Bière');"
        ))
        .unwrap();
    let first = order(&engine, None, &[(1, 1)]);
    sell(&engine, first, CheckoutPaymentMethod::Cash).await;
    let z = do_generate_z_report(&engine, OPERATOR.into())
        .await
        .unwrap();
    assert!(z.success, "{:?}", z.error);

    let cash = order(&engine, None, &[(1, 2), (2, 2)]);
    let cash = sell(&engine, cash, CheckoutPaymentMethod::Cash).await;
    let card = order(&engine, Some(3), &[(1, 1), (2, 1)]);
    sell(&engine, card, CheckoutPaymentMethod::Card).await;
    give_back(&engine, cash, 2).await;
    let table = order(&engine, Some(5), &[(1, 3)]);
    do_sign_table_order(&engine, table).await.unwrap();
    let lost = order(&engine, Some(6), &[(2, 4)]);
    fdm.rule(|_, _| Fate::LoseAnswer);
    let unanswered = do_checkout(&engine, lost, CheckoutPaymentMethod::Card).await;
    assert!(unanswered.is_err() || !unanswered.unwrap().success);
}

/// `(id, label, number, request, answer)` of the archive.
type Row = (i64, String, i64, String, Option<String>);

fn archive(engine: &Engine) -> Vec<Row> {
    let db = engine.db.lock().unwrap();
    let mut stmt = db
        .prepare(
            "SELECT id, event_type, sequence_number, event_data_json, fdm_response_json
             FROM fiscal_events ORDER BY id",
        )
        .unwrap();
    stmt.query_map([], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

fn one<T: rusqlite::types::FromSql>(engine: &Engine, sql: &str) -> T {
    let db = engine.db.lock().unwrap();
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[tokio::test]
async fn a_till_updated_in_the_middle_of_a_day_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    {
        let db = rusqlite::Connection::open(dir.path().join("pos.db")).unwrap();
        db.execute_batch(include_str!("fixtures/day-migration-109.sql"))
            .unwrap();
        // The open day is today's, whenever the test runs (days end at 05:00).
        let today = (pos_fiscal::event::now_in_belgium() - chrono::Duration::hours(5)).date_naive();
        db.execute(
            "UPDATE booking_periods SET booking_date = ?1 WHERE closed_at IS NULL",
            [today.to_string()],
        )
        .unwrap();
    }
    let fdm = LossyFdm::start().await;
    let engine = open(dir.path(), &fdm.url);
    let before = archive(&engine);
    assert_eq!(
        before
            .iter()
            .map(|r| (r.1.as_str(), r.2))
            .collect::<Vec<_>>(),
        [
            ("N", 1),
            ("R", 1),
            ("R", 2),
            ("N", 2),
            ("N", 3),
            ("N", 4),
            ("P", 1)
        ]
    );

    // The sale the old build sent goes again, byte for byte, and is
    // archived under its number.
    let stored: String = one(
        &engine,
        "SELECT request_body FROM pending_signs WHERE status = 'open'",
    );
    let lost: i64 = one(&engine, "SELECT id FROM orders WHERE table_number = 6");
    sell(&engine, lost, CheckoutPaymentMethod::Card).await;
    let sent = fdm.sent_op("signSale");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].body, stored);

    // What the old build signed is copied, refunded and paid.
    let copied = do_copy_ticket(&engine, before[4].0, OPERATOR.into())
        .await
        .unwrap();
    assert!(copied.success, "{:?}", copied.error);
    let ticket = copied.ticket.unwrap();
    let names: Vec<&str> = ticket
        .lines
        .iter()
        .map(|l| l.description.as_str())
        .collect();
    assert_eq!(names, ["Maki saumon", "Biere"]);
    give_back(&engine, before[4].0, 1).await;
    let table: i64 = one(&engine, "SELECT id FROM orders WHERE table_number = 5");
    sell(&engine, table, CheckoutPaymentMethod::Cash).await;
    let x = do_generate_x_report(&engine, OPERATOR.into())
        .await
        .unwrap();
    assert!(x.success, "{:?}", x.error);
    let z = do_generate_z_report(&engine, OPERATOR.into())
        .await
        .unwrap();
    assert!(z.success, "{:?}", z.error);

    // 33,00 + 16,50 - 4,50 before; 18,00 - 12,00 + 36,00 after.
    let after = archive(&engine);
    let z: serde_json::Value = serde_json::from_str(&after[after.len() - 2].3).unwrap();
    assert_eq!(z["reportNo"], 2);
    let sales = &z["turnover"]["transactions"][0];
    assert_eq!(sales["eventLabel"], "N");
    assert_eq!(sales["ticketCount"], 6);
    assert_eq!(sales["amount"], 87.0);

    // The old archive is what it was, and no number is skipped.
    assert_eq!(after[..before.len()], before[..]);
    for label in ["N", "P", "R", "C"] {
        let numbers: Vec<i64> = after.iter().filter(|r| r.1 == label).map(|r| r.2).collect();
        assert_eq!(
            numbers,
            (1..=i64::try_from(numbers.len()).unwrap()).collect::<Vec<_>>(),
            "{label}"
        );
    }
}
