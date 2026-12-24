//! Lines added at the till and by a second handheld while an event of the
//! same table is being built: whatever the order, what an event marks as
//! sent is in it, and what it carries is billed.

use std::sync::Arc;
use std::time::Duration;

use pos_core::order::OrderLine;
use pos_engine::commands::bill_split::{BillUnits, do_cancel_bill_split, do_start_bill_split};
use pos_engine::commands::checkout::{
    CheckoutPaymentMethod, PaymentPart, do_checkout, do_checkout_split,
};
use pos_engine::commands::handheld::{self, Caller};
use pos_engine::commands::order::{AddOrderLineInput, do_add_order_line};
use pos_engine::commands::tables::do_sign_table_order;
use pos_engine::engine::Engine;
use pos_lan_types::{PreBillRequest, ResultRequest, SaleState, SendRequest};
use serde_json::Value;

use crate::support::*;

const TABLE: i32 = 5;
const ROUNDS: u64 = 250;

/// Lands the other parties anywhere in the building of the event, which
/// takes a few hundred microseconds.
fn delay(round: u64, step: u64) -> Duration {
    Duration::from_micros(round * step % 1400)
}

/// Three taps on the till's screen. Refused once the order is being signed
/// or is closed: then nothing was served either.
fn tapping(engine: &Arc<Engine>, order_id: i64, round: u64) -> std::thread::JoinHandle<()> {
    let engine = Arc::clone(engine);
    std::thread::spawn(move || {
        std::thread::sleep(delay(round, 37));
        for _ in 0..3 {
            let _ = do_add_order_line(
                &engine,
                AddOrderLineInput {
                    order_id,
                    menu_item_id: MAKI,
                    quantity: 1,
                    modifiers_json: None,
                    unit_price_cents: None,
                },
            );
            std::thread::sleep(Duration::from_micros(120));
        }
    })
}

/// The second handheld sends a line to the table.
fn sending(engine: &Arc<Engine>, caller: Caller, round: u64) -> tokio::task::JoinHandle<()> {
    let engine = Arc::clone(engine);
    tokio::spawn(async move {
        std::thread::sleep(delay(round, 53));
        let request = SendRequest {
            request_id: uuid(),
            table_number: TABLE,
            lines: vec![line(SAKE, 2)],
        };
        handheld::send_order(&engine, &caller, &request)
            .await
            .unwrap();
    })
}

/// The till sells what is on the table, until it is free.
async fn settle(till: &Till) {
    let open = || till.count("SELECT COALESCE(MAX(id), 0) FROM orders WHERE status = 'open'");
    while open() != 0 {
        let sold = do_checkout(till, open(), CheckoutPaymentMethod::Cash)
            .await
            .unwrap();
        assert!(sold.success, "{:?}", sold.error);
    }
}

fn units(request: &str) -> i64 {
    let request: Value = serde_json::from_str(request).unwrap();
    let lines = request["transaction"]["transactionLines"]
        .as_array()
        .unwrap();
    lines
        .iter()
        .map(|l| {
            let quantity = l["mainProduct"]["quantity"].as_f64().unwrap();
            format!("{quantity:.0}").parse::<i64>().unwrap()
        })
        .sum()
}

/// `(served, billed)`: the units of the journals of the tables sold, and
/// those of the signed sales. A split bill's units are the table's.
fn served_and_billed(till: &Till) -> (i64, i64) {
    let served = till.count(
        "SELECT COALESCE(SUM(quantity), 0) FROM order_entries
         WHERE order_id NOT IN (SELECT child_order_id FROM bill_splits)",
    );
    let db = till.db.lock().unwrap();
    let mut sales = db
        .prepare("SELECT event_data_json FROM fiscal_events WHERE event_type = 'N'")
        .unwrap();
    let billed = sales
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(|json| units(&json.unwrap()))
        .sum();
    (served, billed)
}

/// The till's operator stays logged in; two handhelds.
async fn floor() -> (Till, Handheld, Handheld) {
    let (till, first) = Till::charging().await;
    let second = till.handheld("V3H-SN:0002", APPRENTICE);
    till.at_till(MANAGER);
    (till, first, second)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_line_is_lost_when_the_till_sells() {
    let (till, first, second) = floor().await;
    for round in 0..ROUNDS {
        let order = till.send(&first, TABLE, &[line(SAKE, 1)]).await.order;
        let engine = till.engine();
        let taps = tapping(&engine, order.order_id, round);
        let send = sending(&engine, till.caller(&second), round);
        let sold = do_checkout(&till, order.order_id, CheckoutPaymentMethod::Cash)
            .await
            .unwrap();
        assert!(sold.success, "{:?}", sold.error);
        taps.join().unwrap();
        send.await.unwrap();
        settle(&till).await;
    }
    let (served, billed) = served_and_billed(&till);
    assert_eq!(served - billed, 0, "units served and never billed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_line_is_lost_when_a_handheld_card_sells() {
    let (till, first, second) = floor().await;
    let mut signed = 0;
    for round in 0..ROUNDS {
        let order = till.send(&first, TABLE, &[line(SAKE, 1)]).await.order;
        let reference = uuid();
        till.intent(&first, &reference, order.order_id, 650)
            .await
            .unwrap();
        let engine = till.engine();
        let result = {
            let (engine, caller) = (till.engine(), till.caller(&first));
            let (reference, result) = (reference.clone(), approved(650));
            tokio::spawn(async move {
                let request = ResultRequest { result };
                handheld::payment_result(&engine, &caller, &reference, &request).await
            })
        };
        let taps = tapping(&engine, order.order_id, round);
        let send = sending(&engine, till.caller(&second), round);
        let reply = result.await.unwrap().unwrap();
        taps.join().unwrap();
        send.await.unwrap();
        match reply.sale {
            SaleState::Signed { .. } => signed += 1,
            // The table owes more than the card paid: cash for the rest.
            SaleState::Remaining { .. } => {
                let id = till.count(&format!(
                    "SELECT id FROM eft_payments WHERE reference = '{reference}'"
                ));
                let parts = [PaymentPart::terminal(650, id), PaymentPart::cash()];
                let sold = do_checkout_split(&till, order.order_id, &parts, None)
                    .await
                    .unwrap();
                assert!(sold.success, "{:?}", sold.error);
            }
            other => panic!("{other:?}"),
        }
        settle(&till).await;
    }
    let (served, billed) = served_and_billed(&till);
    assert_eq!(served - billed, 0, "units served and never billed");
    assert!(signed > 0, "the card never closed a table by itself");
}

/// A provisional bill shows only what an event P registered before it, and a
/// P marks nothing it does not carry.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_provisional_bill_never_shows_an_unregistered_line() {
    let (till, first, second) = floor().await;
    for round in 0..ROUNDS {
        let order = till.send(&first, TABLE, &[line(SAKE, 1)]).await.order;
        let engine = till.engine();
        let bill = {
            let (engine, caller) = (till.engine(), till.caller(&first));
            let request_id = uuid();
            tokio::spawn(async move {
                let request = PreBillRequest { request_id };
                handheld::pre_bill(&engine, &caller, order.order_id, &request).await
            })
        };
        let taps = tapping(&engine, order.order_id, round);
        let send = sending(&engine, till.caller(&second), round);
        bill.await.unwrap().unwrap();
        taps.join().unwrap();
        send.await.unwrap();
        do_sign_table_order(&till, order.order_id).await.unwrap();
        settle(&till).await;
    }
    let db = till.db.lock().unwrap();
    let mut events = db
        .prepare(
            "SELECT e.event_data_json,
                    (SELECT SUM(quantity) FROM order_entries WHERE sent_event_id = e.id),
                    (SELECT SUM(quantity) FROM order_entries
                     WHERE order_id = e.order_id AND sent_event_id < e.id)
             FROM fiscal_events e WHERE e.event_type = 'P'",
        )
        .unwrap();
    let rows = events.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)));
    let mut wrong = 0;
    for row in rows.unwrap() {
        let (request, marked, registered): (String, Option<i64>, Option<i64>) = row.unwrap();
        if units(&request) != marked.or(registered).unwrap() {
            wrong += 1;
        }
    }
    assert_eq!(wrong, 0, "bills or orders that differ from the journal");
    drop(events);
    drop(db);
    let (served, billed) = served_and_billed(&till);
    assert_eq!(served - billed, 0, "units served and never billed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_line_is_lost_when_a_bill_is_split() {
    let (till, first, second) = floor().await;
    for round in 0..ROUNDS {
        let order = till.send(&first, TABLE, &[line(SAKE, 3)]).await.order;
        let table = order.order_id;
        let line_id = {
            let db = till.db.lock().unwrap();
            let lines: Vec<OrderLine> =
                pos_db::queries::orders::get_order_lines(&db, table).unwrap();
            lines[0].id
        };
        let engine = till.engine();
        let taps = tapping(&engine, table, round);
        let send = sending(&engine, till.caller(&second), round);
        let units = vec![BillUnits {
            line_id,
            quantity: 1,
        }];
        let split = do_start_bill_split(&till, table, units).await.unwrap();
        taps.join().unwrap();
        if round % 2 == 0 {
            do_cancel_bill_split(&till, split.order.id).unwrap();
        } else {
            let sold = do_checkout(&till, split.order.id, CheckoutPaymentMethod::Cash)
                .await
                .unwrap();
            assert!(sold.success, "{:?}", sold.error);
        }
        // Refused while the bill was open: then it added nothing.
        let _ = send.await;
        settle(&till).await;
    }
    let (served, billed) = served_and_billed(&till);
    assert_eq!(served - billed, 0, "units served and never billed");
}
