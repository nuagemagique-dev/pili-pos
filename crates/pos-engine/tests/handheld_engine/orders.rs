//! Sends and provisional bills.

use std::sync::Arc;

use pos_engine::commands::handheld;
use pos_lan_types::{Registration, RequestState, SlipState};

use crate::support::*;

#[tokio::test]
async fn a_send_opens_the_table_and_is_signed_with_the_handhelds_device_id() {
    let (till, h) = Till::charging().await;
    let mut ramen = line(RAMEN, 1);
    ramen.option_ids = vec![1, 2];
    ramen.note = Some("  Sans oignon ".into());
    let reply = till.send(&h, 5, &[line(SAKE, 2), ramen]).await;

    assert_eq!(reply.registered, Registration::Signed);
    assert_eq!(reply.kitchen_slip, SlipState::NoPrinter);
    assert_eq!(reply.order.total_cents, 1300 + 1050);
    assert_eq!(reply.order.due_cents, 2350);
    assert!(!reply.order.unregistered);
    let ramen = &reply.order.lines[1];
    assert_eq!(ramen.name, "Ramen");
    assert_eq!(ramen.options, ["Doux", "Œuf"]);
    assert_eq!(ramen.note.as_deref(), Some("Sans oignon"));
    assert_eq!(ramen.total_cents, 1050);

    let p = &till.requests("signOrder")[0];
    assert_eq!(p["deviceId"], HARDWARE);
    assert_eq!(p["posId"], till.config().pos_id.as_str());
    assert_eq!(p["terminalId"], till.config().terminal_id.as_str());
    assert_eq!(p["employeeId"], CASHIER);
    // The clock-in of the login, made at the first send, also the device's.
    let work_in = &till.requests("signWorkIn")[0];
    assert_eq!(work_in["deviceId"], HARDWARE);
    assert_eq!(work_in["employeeId"], CASHIER);
}

#[tokio::test]
async fn the_same_request_adds_its_lines_once() {
    let (mut till, mut h) = Till::charging().await;
    let id = uuid();
    let lines = [line(SAKE, 2)];
    let first = till.send_as(&h, &id, 5, &lines).await.unwrap();
    let again = till.send_as(&h, &id, 5, &lines).await.unwrap();
    assert_eq!(first.order, again.order);

    let other = till.send_as(&h, &id, 5, &[line(SAKE, 3)]).await;
    assert_eq!(code(other), "request_reused");
    let other = till.send_as(&h, &id, 6, &lines).await;
    assert_eq!(code(other), "request_reused");

    till.crash();
    till.log_in(&mut h, CASHIER);
    let restarted = till.send_as(&h, &id, 5, &lines).await.unwrap();
    assert_eq!(first.order, restarted.order);
    assert_eq!(till.count("SELECT COUNT(*) FROM order_lines"), 1);
    assert_eq!(till.fdm.sent_op("signOrder").len(), 1);
}

#[tokio::test]
async fn a_request_stays_the_handhelds_after_pairing_again() {
    let (till, h) = Till::charging().await;
    let (id, lines) = (uuid(), [line(SAKE, 2)]);
    let first = till.send_as(&h, &id, 5, &lines).await.unwrap();
    till.at_till(MANAGER);
    handheld::revoke(&till, h.id).unwrap();
    till.lock_till();

    let stranger = till.handheld("V3H-OTHER", CASHIER);
    let taken = till.send_as(&stranger, &id, 5, &lines).await;
    assert_eq!(code(taken), "request_reused");
    let again = till.handheld(HARDWARE, CASHIER);
    let status = |h| handheld::request_status(&till, &till.caller(h), &id);
    assert_eq!(code(status(&stranger)), "not_found");
    assert_eq!(status(&again).unwrap().state, RequestState::Done);
    let repeat = till.send_as(&again, &id, 5, &lines).await.unwrap();
    assert_eq!(first.order, repeat.order);
    assert_eq!(till.count("SELECT COUNT(*) FROM order_lines"), 1);
    assert_eq!(till.fdm.sent_op("signOrder").len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_same_request_twice_at_once_adds_its_lines_once() {
    let (till, h) = Till::charging().await;
    let till = Arc::new(till);
    let id = uuid();
    let tasks: Vec<_> = (0..6)
        .map(|_| {
            let (till, h, id) = (Arc::clone(&till), h.clone(), id.clone());
            tokio::spawn(async move { till.send_as(&h, &id, 5, &[line(SAKE, 2)]).await })
        })
        .collect();
    for task in tasks {
        let reply = task.await.unwrap().unwrap();
        assert_eq!(reply.order.total_cents, 1300);
        assert_eq!(reply.registered, Registration::Signed);
    }
    assert_eq!(till.count("SELECT COUNT(*) FROM order_lines"), 1);
    assert_eq!(till.count("SELECT COUNT(*) FROM orders"), 1);
    assert_eq!(till.fdm.sent_op("signOrder").len(), 1);
}

#[tokio::test]
async fn a_send_is_all_or_nothing_and_leaves_no_empty_order() {
    let (till, h) = Till::charging().await;
    let refused = [
        (line(BOWL, 1), "product_unavailable|product=4"),
        (line(FREE_PRICE, 1), "product_unavailable|product=5"),
        (line(999, 1), "product_unavailable|product=999"),
        (line(SAKE, 0), "quantity_positive"),
        (line(SAKE, 1000), "bad_request"),
    ];
    for (bad, expected) in refused {
        let sent = till.send_as(&h, &uuid(), 5, &[line(SAKE, 1), bad]).await;
        assert_eq!(code(sent), expected);
    }
    // One option at least.
    let sent = till.send_as(&h, &uuid(), 5, &[line(RAMEN, 1)]).await;
    assert!(code(sent).starts_with("modifier_count|"));
    let mut unknown = line(RAMEN, 1);
    unknown.option_ids = vec![77];
    let sent = till.send_as(&h, &uuid(), 5, &[unknown]).await;
    assert_eq!(code(sent), "modifier_unknown|modifier=77");
    let mut long = line(SAKE, 1);
    long.note = Some("x".repeat(61));
    let sent = till.send_as(&h, &uuid(), 5, &[long]).await;
    assert!(code(sent).starts_with("note_too_long"));
    till.db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO menu_item_sold_out (menu_item_id, set_by) VALUES (1, 'x')",
            [],
        )
        .unwrap();
    let sent = till.send_as(&h, &uuid(), 5, &[line(SAKE, 1)]).await;
    assert_eq!(code(sent), "product_sold_out|product=1");
    // Nothing on a free table, and a table the plan does not have.
    assert_eq!(
        code(till.send_as(&h, &uuid(), 5, &[]).await),
        "order_no_lines"
    );
    let sent = till.send_as(&h, &uuid(), 4000, &[line(MAKI, 1)]).await;
    assert_eq!(code(sent), "not_found");
    assert_eq!(
        code(till.send_as(&h, "x", 5, &[line(MAKI, 1)]).await),
        "bad_request"
    );

    assert_eq!(till.count("SELECT COUNT(*) FROM order_lines"), 0);
    assert_eq!(
        till.count("SELECT COUNT(*) FROM orders WHERE status = 'open'"),
        0
    );
    assert_eq!(till.count("SELECT COUNT(*) FROM handheld_requests"), 0);
    assert!(till.fdm.sent_op("signOrder").is_empty());
}

#[tokio::test]
async fn without_the_fdm_the_lines_wait_and_the_same_request_signs_them() {
    let (till, h) = Till::charging().await;
    till.fdm_up(false);
    let id = uuid();
    let lines = [line(SAKE, 1)];
    let reply = till.send_as(&h, &id, 5, &lines).await.unwrap();
    let Registration::Pending { code } = reply.registered else {
        panic!("{reply:?}");
    };
    assert_eq!(code.code, "fdm");
    assert!(reply.order.unregistered);
    let status = handheld::request_status(&till, &till.caller(&h), &id).unwrap();
    assert_eq!(status.state, RequestState::Done);

    till.fdm_up(true);
    let reply = till.send_as(&h, &id, 5, &lines).await.unwrap();
    assert_eq!(reply.registered, Registration::Signed);
    assert!(!reply.order.unregistered);
    assert_eq!(reply.order.lines.len(), 1);
    // The clock-in that failed with the first try came with the second.
    assert_eq!(till.requests("signWorkIn").len(), 1);

    // An empty send signs what the table still has.
    till.fdm_up(false);
    till.send(&h, 5, &[line(MAKI, 1)]).await;
    till.fdm_up(true);
    let reply = till.send(&h, 5, &[]).await;
    assert_eq!(reply.registered, Registration::Signed);
    assert_eq!(reply.order.lines.len(), 2);
}

#[tokio::test]
async fn a_lost_fdm_answer_is_resolved_by_the_next_send_with_the_same_bytes() {
    let (till, h) = Till::charging().await;
    till.fdm.lose_first("signOrder");
    let id = uuid();
    let reply = till.send_as(&h, &id, 5, &[line(SAKE, 1)]).await.unwrap();
    assert!(matches!(reply.registered, Registration::Pending { .. }));

    // Another draft for the same table: the awaited answer comes first.
    let reply = till.send(&h, 5, &[line(MAKI, 1)]).await;
    assert_eq!(reply.registered, Registration::Signed);
    assert_eq!(reply.order.lines.len(), 2);
    let sent = till.fdm.sent_op("signOrder");
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[0].body, sent[1].body);
    for p in till.requests("signOrder") {
        assert_eq!(p["deviceId"], HARDWARE);
    }
    let reply = till.send_as(&h, &id, 5, &[line(SAKE, 1)]).await.unwrap();
    assert_eq!(reply.order.lines.len(), 2);
}

#[tokio::test]
async fn a_table_on_the_tills_screen_is_refused_except_for_a_repeat() {
    let (till, h) = Till::charging().await;
    let id = uuid();
    let order = till
        .send_as(&h, &id, 5, &[line(SAKE, 1)])
        .await
        .unwrap()
        .order
        .order_id;
    till.at_till(MANAGER);
    pos_engine::commands::session::do_set_active_order(&till, Some(order)).unwrap();

    let busy = "table_in_use_on_till|table=5";
    assert_eq!(
        code(till.send_as(&h, &uuid(), 5, &[line(SAKE, 1)]).await),
        busy
    );
    assert_eq!(code(till.pre_bill(&h, &uuid(), order).await), busy);
    assert_eq!(code(till.intent(&h, &uuid(), order, 650).await), busy);
    assert!(till.send_as(&h, &id, 5, &[line(SAKE, 1)]).await.is_ok());
    let tables = handheld::tables(&till, &till.caller(&h)).unwrap();
    let card = tables.tables.iter().find(|t| t.number == 5).unwrap();
    assert_eq!(card.busy, Some(pos_lan_types::TableBusy::OnTill));
    // Another table is free to use.
    assert!(till.send_as(&h, &uuid(), 6, &[line(SAKE, 1)]).await.is_ok());
}

#[tokio::test]
async fn a_provisional_bill_prints_on_the_handheld_only_and_once() {
    let (till, h) = Till::charging().await;
    let printer = pos_engine_testkit::PrinterSink::start().await;
    till.config().printer_address = Some(printer.addr.clone());
    let order = till.send(&h, 5, &[line(SAKE, 1)]).await.order.order_id;
    assert_eq!(printer.settle_slips(1).await.len(), 1);

    let id = uuid();
    let bill = till.pre_bill(&h, &id, order).await.unwrap();
    let bytes = bill.document.escpos().unwrap();
    let text =
        pos_print::render::render_plain_text_for(&bytes, pos_core::config::PaperWidth::Handheld);
    assert!(text.contains("PRO FORMA"), "{text}");
    assert!(text.contains("Sake"), "{text}");
    assert_eq!(till.requests("signPreBill")[0]["deviceId"], HARDWARE);

    assert_eq!(till.pre_bill(&h, &id, order).await.unwrap(), bill);
    assert_eq!(till.fdm.sent_op("signPreBill").len(), 1);
    assert!(printer.settle(1).await.is_empty(), "no receipt at the till");
    let other = till.send(&h, 6, &[line(SAKE, 1)]).await.order.order_id;
    assert_eq!(code(till.pre_bill(&h, &id, other).await), "request_reused");
    assert_eq!(
        code(till.pre_bill(&h, &uuid(), 9999).await),
        "order_not_open"
    );
}

#[tokio::test]
async fn a_provisional_bill_whose_answer_was_lost_comes_with_the_next_try() {
    let (till, h) = Till::charging().await;
    let order = till.send(&h, 5, &[line(SAKE, 1)]).await.order.order_id;
    till.fdm.lose_first("signPreBill");
    let id = uuid();
    assert!(code(till.pre_bill(&h, &id, order).await).starts_with("fdm|"));
    let bill = till.pre_bill(&h, &id, order).await.unwrap();
    assert_ne!(bill.document.escpos().unwrap(), Vec::<u8>::new());
    let sent = till.fdm.sent_op("signPreBill");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].body, sent[1].body);

    // Resolved by an operation of the till: not printed there, and the
    // handheld gets a new one.
    let printer = pos_engine_testkit::PrinterSink::start().await;
    till.config().printer_address = Some(printer.addr.clone());
    till.fdm.lose_first("signPreBill");
    let id = uuid();
    assert!(code(till.pre_bill(&h, &id, order).await).starts_with("fdm|"));
    let other = till.till_adds(9, MAKI, 1);
    till.at_till(MANAGER);
    pos_engine::commands::tables::do_sign_table_order(&till, other)
        .await
        .unwrap();
    assert_eq!(printer.settle(1).await, Vec::<String>::new());
    till.pre_bill(&h, &id, order).await.unwrap();
    assert_eq!(till.fdm.sent_op("signPreBill").len(), 5);
}

#[tokio::test]
async fn the_menu_and_the_tables_change_their_revision_with_what_they_show() {
    let (till, h) = Till::charging().await;
    let menu = handheld::menu(&till, &till.caller(&h)).unwrap();
    let ids: Vec<i64> = menu
        .categories
        .iter()
        .flat_map(|c| c.products.iter().map(|p| p.id))
        .collect();
    assert_eq!(ids, [SAKE, MAKI, RAMEN], "no weight, no open price");
    let sake = &menu.categories[0].products[0];
    assert_eq!(sake.names.zh.as_deref(), Some("清酒"));
    let group = &menu.categories[1].products[1].groups[0];
    assert_eq!((group.min, group.max), (1, Some(2)));
    assert_eq!(group.options[0].names.zh.as_deref(), Some("不辣"));
    assert_eq!(menu.quick_notes[0].name, "Sans wasabi");
    assert_eq!(menu.quick_notes[0].zh.as_deref(), Some("不要芥末"));

    let before = handheld::changes(&till).unwrap();
    assert_eq!(before.menu_rev, menu.menu_rev);
    let order = till.send(&h, 5, &[line(SAKE, 1)]).await.order.order_id;
    let sent = handheld::changes(&till).unwrap();
    assert_ne!(before.tables_rev, sent.tables_rev);
    assert_eq!(before.menu_rev, sent.menu_rev);
    let caller = till.caller(&h);
    assert_eq!(
        handheld::tables(&till, &caller).unwrap().tables_rev,
        sent.tables_rev
    );
    let live = handheld::live_state(&till);
    till.at_till(MANAGER);
    pos_engine::commands::session::do_set_active_order(&till, Some(order)).unwrap();
    assert_ne!(live, handheld::live_state(&till));
    assert_ne!(
        sent.tables_rev,
        handheld::changes(&till).unwrap().tables_rev
    );

    let shown = handheld::table_order(&till, &caller, 5).unwrap();
    assert_eq!(shown.order.unwrap().lines[0].product_id, SAKE);
    assert_eq!(shown.table.opened_by_initial.as_deref(), Some("C"));
    assert_eq!(
        handheld::table_order(&till, &caller, 6).unwrap().order,
        None
    );
    assert_eq!(
        code(handheld::table_order(&till, &caller, 4000)),
        "not_found"
    );
}
