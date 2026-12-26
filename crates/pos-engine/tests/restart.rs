//! A till that stops and starts again: the engine is opened with
//! `Engine::open` on a database file, as the shells do, and the process is
//! really killed while the FDM holds its answer.

#![cfg(all(feature = "hubrise", unix))]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use pos_core::order::OrderType;
use pos_core::user::{User, UserRole};
use pos_engine::commands::bill_split::{BillUnits, do_start_bill_split};
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order, do_remove_order_line,
};
use pos_engine::commands::report::do_generate_z_report;
use pos_engine::commands::settings::{ERR_OPEN_ORDERS, do_set_training_mode};
use pos_engine::commands::tables::{do_sign_pre_bill, do_sign_table_order};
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
        config.fdm_simulator = std::env::var_os("PILI_FDM_BIN").is_none();
        config.printer_address = None;
    }
    let name = "Test";
    engine
        .db
        .lock()
        .unwrap()
        .execute_batch(&format!(
            "INSERT OR IGNORE INTO users (insz, name, role, active)
                VALUES ('{OPERATOR}', '{name}', 'admin', 1);
             INSERT OR IGNORE INTO categories (id, sort_order, active) VALUES (900, 0, 1);
             INSERT OR IGNORE INTO menu_items
                (id, category_id, price_cents, vat_code, kitchen_printer, sort_order, active)
                VALUES (900, 900, 1000, 'B', 0, 0, 1);
             INSERT OR IGNORE INTO translations (entity_type, entity_id, field, lang, value)
                VALUES ('menu_item', 900, 'name', 'fr', 'Maki');"
        ))
        .unwrap();
    *engine.session.lock().unwrap() = Some(User {
        insz: OPERATOR.into(),
        name: name.into(),
        role: UserRole::Admin,
        active: true,
        has_pin: false,
        presence_only: false,
    });
    engine
}

fn table(engine: &Engine, number: i32, quantity: i32) -> (i64, i64) {
    let order = do_create_order(
        engine,
        CreateOrderInput {
            order_type: OrderType::DineIn,
            table_number: Some(number),
            user_insz: OPERATOR.into(),
        },
    )
    .unwrap()
    .id;
    if quantity == 0 {
        return (order, 0);
    }
    let line = do_add_order_line(
        engine,
        AddOrderLineInput {
            order_id: order,
            menu_item_id: 900,
            quantity,
            modifiers_json: None,
            unit_price_cents: None,
        },
    )
    .unwrap();
    (order, line.id)
}

fn text(engine: &Engine, sql: &str, id: i64) -> String {
    let db = engine.db.lock().unwrap();
    db.query_row(sql, [id], |r| r.get(0)).unwrap()
}

fn order_status(engine: &Engine, id: i64) -> String {
    text(engine, "SELECT status FROM orders WHERE id = ?1", id)
}

/// `(label, number)` of the archive, oldest first.
fn archive(engine: &Engine) -> Vec<(String, i64)> {
    let db = engine.db.lock().unwrap();
    let mut stmt = db
        .prepare("SELECT event_type, sequence_number FROM fiscal_events ORDER BY id")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[tokio::test]
async fn a_restart_settles_everything_the_stop_left_behind() {
    let dir = tempfile::tempdir().unwrap();
    let fdm = LossyFdm::start().await;
    let engine = open(dir.path(), &fdm.url);
    let (empty, _) = table(&engine, 1, 0);
    let (split, line) = table(&engine, 2, 3);
    let units = vec![BillUnits {
        line_id: line,
        quantity: 1,
    }];
    let bill = do_start_bill_split(&engine, split, units)
        .await
        .unwrap()
        .order
        .id;
    // What a stop in the middle of a refund, of a card payment and of an
    // online order leaves: no command stops there on its own.
    let (refund, online) = {
        let db = engine.db.lock().unwrap();
        db.execute_batch(&format!(
            "INSERT INTO orders (order_type, status, user_insz) VALUES ('takeaway', 'open', '{OPERATOR}');
             INSERT INTO order_lines (order_id, menu_item_id, quantity, unit_price_cents, vat_code, name)
                VALUES (last_insert_rowid(), 900, -1, 1000, 'B', 'Maki');"
        ))
        .unwrap();
        let refund: i64 = db
            .query_row("SELECT MAX(id) FROM orders", [], |r| r.get(0))
            .unwrap();
        db.execute(
            "INSERT INTO orders (order_type, status, user_insz, hubrise_order_id)
             VALUES ('takeaway', 'open', ?1, 'hr-1')",
            [OPERATOR],
        )
        .unwrap();
        let online = db.last_insert_rowid();
        db.execute(
            "INSERT INTO order_lines (order_id, menu_item_id, quantity, unit_price_cents, vat_code, name)
             VALUES (?1, 900, 1, 1000, 'B', 'Maki')",
            [online],
        )
        .unwrap();
        db.execute(
            "INSERT INTO webshop_orders (order_id, hubrise_order_id, channel, fiscal_state)
             VALUES (?1, 'hr-1', 'Uber Eats', 'signing')",
            [online],
        )
        .unwrap();
        (refund, online)
    };
    let (charged, _) = table(&engine, 3, 1);
    let card = pos_db::queries::eft::insert_sent(
        &engine.db.lock().unwrap(),
        &pos_db::queries::eft::NewPayment {
            reference: "ref-1",
            order_id: charged,
            terminal_kind: "worldline_terminal_api",
            amount_cents: 1000,
            user_insz: OPERATOR,
        },
    )
    .unwrap();
    drop(engine);

    let engine = open(dir.path(), &fdm.url);
    let online_state = "SELECT fiscal_state FROM webshop_orders WHERE order_id = ?1";
    assert_eq!(order_status(&engine, empty), "voided", "an empty table");
    assert_eq!(order_status(&engine, bill), "voided", "an unpaid bill");
    assert_eq!(
        order_status(&engine, split),
        "open",
        "the table of the bill"
    );
    assert_eq!(
        order_status(&engine, refund),
        "voided",
        "an unsigned refund"
    );
    assert_eq!(text(&engine, online_state, online), "pending");
    assert_eq!(
        text(
            &engine,
            "SELECT status FROM eft_payments WHERE id = ?1",
            card
        ),
        "unknown"
    );
    // The table that had a bill is sold whole.
    let sale = do_checkout(&engine, split, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    let total = "SELECT CAST(total_cents AS TEXT) FROM orders WHERE id = ?1";
    assert_eq!(text(&engine, total, split), "3000");
}

/// The till of [`kill_while_signing`], in a process of its own.
#[tokio::test]
#[ignore = "run by the tests of this file, in a process they kill"]
async fn the_till_that_gets_killed() {
    let dir = std::env::var("RESTART_DIR").unwrap();
    let engine = open(Path::new(&dir), &std::env::var("RESTART_FDM").unwrap());
    let op = std::env::var("RESTART_OP").unwrap();
    let (order, _) = table(&engine, 7, 2);
    let done = do_checkout(&engine, order, CheckoutPaymentMethod::Card).await;
    if op == "signReportTurnoverZ" {
        assert!(done.unwrap().success);
        let _ = do_generate_z_report(&engine, OPERATOR.into()).await;
    }
    // The parent never lets it get this far.
    std::process::exit(3);
}

/// Kill the till once the FDM signed its first `op` and holds the answer.
async fn kill_while_signing(dir: &Path, fdm: &LossyFdm, op: &'static str) {
    fdm.first(op, Fate::Delay(Duration::from_secs(8)));
    let mut till = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "the_till_that_gets_killed", "--ignored"])
        .env("RESTART_DIR", dir)
        .env("RESTART_FDM", &fdm.url)
        .env("RESTART_OP", op)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..600 {
        if !fdm.sent_op(op).is_empty() {
            break;
        }
        assert!(till.try_wait().unwrap().is_none(), "the till stopped alone");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(fdm.sent_op(op).len(), 1);
    // SIGKILL: no destructor, no flush.
    till.kill().unwrap();
    let status = till.wait().unwrap();
    assert_eq!(status.code(), None, "killed, not ended: {status}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_till_killed_during_a_sale_sells_it_once() {
    let dir = tempfile::tempdir().unwrap();
    let fdm = LossyFdm::start().await;
    kill_while_signing(dir.path(), &fdm, "signSale").await;

    let engine = open(dir.path(), &fdm.url);
    assert!(archive(&engine).is_empty(), "the answer never came");
    let order: i64 = text(
        &engine,
        "SELECT CAST(id AS TEXT) FROM orders WHERE table_number = ?1",
        7,
    )
    .parse()
    .unwrap();
    assert_eq!(order_status(&engine, order), "open");
    let again = do_checkout(&engine, order, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert!(again.success, "{:?}", again.error);
    let sent = fdm.sent_op("signSale");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].body, sent[1].body, "the same bytes");
    let signed = |i: usize| sent[i].answer.as_ref().unwrap()["data"]["signSale"]["fdmRef"].clone();
    assert_eq!(signed(0), signed(1), "signed once");
    assert_eq!(archive(&engine), [("N".to_string(), 1)]);
    assert_eq!(order_status(&engine, order), "closed");

    // The next sale takes the next number.
    let (next, _) = table(&engine, 8, 1);
    let next = do_checkout(&engine, next, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert!(next.success, "{:?}", next.error);
    assert_eq!(
        archive(&engine),
        [("N".to_string(), 1), ("N".to_string(), 2)]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_till_killed_during_a_z_closes_the_day_once() {
    let dir = tempfile::tempdir().unwrap();
    let fdm = LossyFdm::start().await;
    kill_while_signing(dir.path(), &fdm, "signReportTurnoverZ").await;

    let engine = open(dir.path(), &fdm.url);
    let z = do_generate_z_report(&engine, OPERATOR.into())
        .await
        .unwrap();
    assert!(z.success, "{:?}", z.error);
    let sent = fdm.sent_op("signReportTurnoverZ");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].body, sent[1].body, "the same bytes");
    let labels: Vec<_> = archive(&engine)
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    assert_eq!(labels, ["N", "R", "R"]);
    let reports = "SELECT CAST(COUNT(*) AS TEXT) FROM z_reports WHERE id > ?1";
    assert_eq!(text(&engine, reports, 0), "1");
    // Nothing left to close.
    let empty = do_generate_z_report(&engine, OPERATOR.into()).await;
    assert!(empty.is_err() || !empty.unwrap().success);
}

fn training(engine: &Engine) -> bool {
    engine.config.lock().unwrap().training_mode
}

fn labels(engine: &Engine) -> Vec<String> {
    archive(engine)
        .into_iter()
        .map(|(label, _)| label)
        .collect()
}

/// 2026-12-26: a training table left open was sold for real after a restart.
#[tokio::test]
async fn a_restart_never_turns_a_training_order_into_a_real_sale() {
    let dir = tempfile::tempdir().unwrap();
    let fdm = LossyFdm::start().await;
    let engine = open(dir.path(), &fdm.url);
    do_set_training_mode(&engine, true, None).unwrap();
    let (sent, _) = table(&engine, 1, 2);
    do_sign_table_order(&engine, sent).await.unwrap();
    drop(engine);

    let engine = open(dir.path(), &fdm.url);
    let sale = do_checkout(&engine, sent, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    assert_eq!(labels(&engine), ["T", "T"], "never an N");
    assert!(!do_set_training_mode(&engine, false, None).unwrap());
}

/// Nothing was signed for this order: only the kept mode says what it is.
#[tokio::test]
async fn a_restart_stays_in_training_for_an_order_never_sent() {
    let dir = tempfile::tempdir().unwrap();
    let fdm = LossyFdm::start().await;
    let engine = open(dir.path(), &fdm.url);
    do_set_training_mode(&engine, true, None).unwrap();
    let (unsent, _) = table(&engine, 1, 1);
    drop(engine);

    let engine = open(dir.path(), &fdm.url);
    assert!(training(&engine));
    assert_eq!(
        do_set_training_mode(&engine, false, None).unwrap_err(),
        ERR_OPEN_ORDERS
    );
    let sale = do_checkout(&engine, unsent, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    assert_eq!(labels(&engine), ["T"]);
    drop(engine);

    // Nothing open any more: back to the mode of `pos.json`.
    assert!(!training(&open(dir.path(), &fdm.url)));
}

/// The database of a version that did not keep the mode.
#[tokio::test]
async fn an_older_database_starts_in_the_mode_its_orders_were_signed_in() {
    let dir = tempfile::tempdir().unwrap();
    let fdm = LossyFdm::start().await;
    let engine = open(dir.path(), &fdm.url);
    engine.config.lock().unwrap().training_mode = true;
    let (sent, _) = table(&engine, 1, 1);
    do_sign_table_order(&engine, sent).await.unwrap();
    engine
        .db
        .lock()
        .unwrap()
        .execute("DELETE FROM owner_settings", [])
        .unwrap();
    drop(engine);

    assert!(training(&open(dir.path(), &fdm.url)));
}

/// A till that already mixed both: each order goes on in its own mode only,
/// and both can be finished.
#[tokio::test]
async fn an_order_is_signed_in_the_mode_it_was_taken_in_only() {
    let dir = tempfile::tempdir().unwrap();
    let fdm = LossyFdm::start().await;
    let engine = open(dir.path(), &fdm.url);
    let (real, _) = table(&engine, 1, 1);
    do_sign_table_order(&engine, real).await.unwrap();
    engine.config.lock().unwrap().training_mode = true;
    let (lesson, _) = table(&engine, 2, 1);
    do_sign_table_order(&engine, lesson).await.unwrap();

    let refused = |r: pos_engine::commands::checkout::CheckoutResult| {
        assert!(!r.success);
        assert_eq!(r.error.as_deref(), Some("order_other_mode"));
    };
    let pay = CheckoutPaymentMethod::Cash;
    refused(do_checkout(&engine, real, pay).await.unwrap());
    assert_eq!(
        do_sign_pre_bill(&engine, real).await.unwrap_err(),
        "order_other_mode"
    );
    engine.config.lock().unwrap().training_mode = false;
    refused(do_checkout(&engine, lesson, pay).await.unwrap());
    let more = AddOrderLineInput {
        order_id: lesson,
        menu_item_id: 900,
        quantity: 1,
        modifiers_json: None,
        unit_price_cents: None,
    };
    do_add_order_line(&engine, more).unwrap();
    assert_eq!(
        do_sign_table_order(&engine, lesson).await.unwrap_err(),
        "order_other_mode"
    );
    assert_eq!(labels(&engine), ["P", "T"], "nothing was signed");

    assert!(do_checkout(&engine, real, pay).await.unwrap().success);
    // Only the training order is left: it does not keep the till out of training.
    assert!(do_set_training_mode(&engine, true, None).unwrap());
    let sale = do_checkout(&engine, lesson, pay).await.unwrap();
    assert!(sale.success, "{:?}", sale.error);
    assert_eq!(labels(&engine), ["P", "T", "N", "T"]);
}

/// A table emptied in training is free for real guests, not stuck.
#[tokio::test]
async fn a_table_emptied_in_training_serves_a_real_one() {
    let dir = tempfile::tempdir().unwrap();
    let fdm = LossyFdm::start().await;
    let engine = open(dir.path(), &fdm.url);
    do_set_training_mode(&engine, true, None).unwrap();
    let (lesson, line) = table(&engine, 1, 1);
    do_sign_table_order(&engine, lesson).await.unwrap();
    do_remove_order_line(&engine, line).unwrap();
    // The correction is not registered yet: a real P would carry it.
    assert_eq!(
        do_set_training_mode(&engine, false, None).unwrap_err(),
        ERR_OPEN_ORDERS
    );
    do_sign_table_order(&engine, lesson).await.unwrap();
    do_set_training_mode(&engine, false, None).unwrap();

    let (real, _) = table(&engine, 1, 1);
    let sale = do_checkout(&engine, real, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    assert_eq!(labels(&engine), ["T", "T", "N"]);
}
