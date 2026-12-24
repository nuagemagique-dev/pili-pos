//! Card payments: the intent, the result, the sale and the ticket.

use std::sync::Arc;

use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::delivery::do_print_missing_original;
use pos_engine::commands::eft::{
    ManualCardKind, ManualEftOutcome, do_eft_check, do_eft_resolve_by_hand,
};
use pos_engine::commands::handheld::{self, OpenPaymentState};
use pos_engine::commands::order::{do_remove_order_line, do_update_order_line_quantity};
use pos_lan_types::{CardResult, CardType, PaymentStatus, PrintedRequest, SaleState, TableBusy};

use crate::support::*;

/// A table with one saké, 6,50.
async fn table(till: &Till, h: &Handheld, number: i32) -> i64 {
    till.send(h, number, &[line(SAKE, 1)]).await.order.order_id
}

fn busy(till: &Till, h: &Handheld, number: i32) -> Option<TableBusy> {
    let tables = handheld::tables(till, &till.caller(h)).unwrap().tables;
    tables.iter().find(|t| t.number == number).unwrap().busy
}

fn resolve_by_hand(till: &Till, reference: &str, outcome: ManualEftOutcome) {
    till.at_till(MANAGER);
    let id = till.count(&format!(
        "SELECT id FROM eft_payments WHERE reference = '{reference}'"
    ));
    let (reason, pin) = ("journal".to_string(), PIN.to_string());
    do_eft_resolve_by_hand(till, id, outcome, reason, MANAGER.into(), pin).unwrap();
    till.lock_till();
}

#[tokio::test]
async fn an_approved_payment_signs_the_sale_and_returns_its_ticket() {
    let (till, h) = Till::charging().await;
    let printer = pos_engine_testkit::PrinterSink::start().await;
    till.config().printer_address = Some(printer.addr.clone());
    let order = table(&till, &h, 5).await;
    let reference = uuid();
    let intent = till.intent(&h, &reference, order, 650).await.unwrap();
    assert_eq!(intent.amount_cents, 650);
    assert_eq!(intent.reference, reference);
    assert_eq!(busy(&till, &h, 5), Some(TableBusy::PaymentInProgress));
    assert_eq!(
        till.text("SELECT terminal_kind FROM eft_payments").unwrap(),
        "handheld:worldline_tap"
    );

    let reply = till.result(&h, &reference, approved(650)).await.unwrap();
    assert_eq!(reply.status, PaymentStatus::Approved);
    let (event, ticket) = signed(reply);
    let text =
        pos_print::render::render_plain_text_for(&ticket, pos_core::config::PaperWidth::Handheld);
    assert!(text.contains("Sake"), "{text}");
    assert_eq!(till.sales(), 1);

    let sale = &till.requests("signSale")[0];
    assert_eq!(sale["deviceId"], HARDWARE);
    assert_eq!(sale["posId"], till.config().pos_id.as_str());
    assert_eq!(sale["terminalId"], till.config().terminal_id.as_str());
    assert_eq!(sale["employeeId"], CASHIER);
    let paid = &sale["financials"][0];
    assert_eq!(paid["inputMethod"], "AUTOMATIC");
    assert_eq!(paid["provider"], "Bancontact");
    assert_eq!(paid["reference"], "WL-1");
    assert_eq!(
        till.text("SELECT masked_pan FROM eft_payments").unwrap(),
        "****1234"
    );
    // Not at the till: no ticket, no drawer; the slip was the send's.
    assert_eq!(printer.settle(1).await, Vec::<String>::new());
    assert_eq!(printer.drawer_kicks(), 0);
    assert!(!till_printed(&till, event));

    // Repeated: the same sale, the same ticket.
    let again = till.result(&h, &reference, approved(650)).await.unwrap();
    assert_eq!(signed(again), (event, ticket.clone()));
    let read = handheld::payment(&till, &till.caller(&h), &reference).unwrap();
    assert_eq!(signed(read), (event, ticket));
    assert_eq!(till.sales(), 1);
}

fn till_printed(till: &Till, event: i64) -> bool {
    let db = till.db.lock().unwrap();
    pos_db::queries::prints::original_printed(&db, event).unwrap()
}

#[tokio::test]
async fn the_print_is_recorded_once_or_done_at_the_till() {
    let (till, h) = Till::charging().await;
    let other = till.handheld("V3H-SN:0002", MANAGER);
    let printer = pos_engine_testkit::PrinterSink::start().await;
    let mut events = Vec::new();
    for number in [5, 6] {
        let order = table(&till, &h, number).await;
        let reference = uuid();
        till.intent(&h, &reference, order, 650).await.unwrap();
        let reply = till.result(&h, &reference, approved(650)).await.unwrap();
        events.push((reference, signed(reply).0));
    }
    till.config().printer_address = Some(printer.addr.clone());
    let report_print = |h: &Handheld, event: i64, at: &str| {
        let printed_at = at.to_string();
        handheld::ticket_printed(
            &till,
            &till.caller(h),
            event,
            &PrintedRequest { printed_at },
        )
    };
    let at = "2026-12-24T10:00:00Z";
    assert_eq!(code(report_print(&other, events[0].1, at)), "not_found");
    assert_eq!(code(report_print(&h, 9999, at)), "not_found");
    assert_eq!(code(report_print(&h, events[0].1, "noon")), "bad_request");
    report_print(&h, events[0].1, at).unwrap();
    report_print(&h, events[0].1, at).unwrap();
    let reply = handheld::payment(&till, &till.caller(&h), &events[0].0).unwrap();
    assert!(matches!(
        reply.sale,
        SaleState::Signed {
            already_printed: true,
            ..
        }
    ));
    till.at_till(MANAGER);
    let again = do_print_missing_original(&till, events[0].1).await;
    assert_eq!(again, Err("already_printed".into()));
    // Out of paper on the handheld: the till prints the original.
    do_print_missing_original(&till, events[1].1).await.unwrap();
    assert_eq!(printer.settle(1).await.len(), 1);
    assert!(till_printed(&till, events[1].1));
}

/// The handheld reserves the original before its printer starts, so the till
/// does not print a second one (R5).
#[tokio::test]
async fn an_original_is_printed_at_one_place() {
    let (till, h) = Till::charging().await;
    let other = till.handheld("V3H-SN:0002", MANAGER);
    let printer = pos_engine_testkit::PrinterSink::start().await;
    let order = table(&till, &h, 5).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    let (event, _) = signed(till.result(&h, &reference, approved(650)).await.unwrap());
    till.config().printer_address = Some(printer.addr.clone());
    let claim = |h: &Handheld| {
        handheld::claim_ticket(&till, &till.caller(h), event).map(|c| c.already_printed)
    };
    till.at_till(MANAGER);
    let at_till = || do_print_missing_original(&till, event);
    let taken = Err("handheld_ticket_claimed".to_string());

    assert_eq!(code(claim(&other)), "not_found");
    assert_eq!(claim(&h), Ok(false));
    assert_eq!(at_till().await, taken);
    assert_eq!(claim(&h), Ok(false), "renewed: the answer was lost");
    // The release of another device changes nothing.
    handheld::release_ticket(&till, &till.caller(&other), event).unwrap();
    assert_eq!(at_till().await, taken);

    // The till prints it now: the handheld waits.
    handheld::release_ticket(&till, &till.caller(&h), event).unwrap();
    till.originals_printing.lock().unwrap().insert(event);
    assert_eq!(code(claim(&h)), "handheld_ticket_claimed");
    till.originals_printing.lock().unwrap().clear();

    // A dead handheld holds it for two minutes, whatever the clock does.
    for moved in ["-119 seconds", "-121 seconds", "+1 hour"] {
        claim(&h).unwrap();
        till.db
            .lock()
            .unwrap()
            .execute(
                "UPDATE handheld_ticket_claims SET claimed_at = datetime('now', ?1)",
                [moved],
            )
            .unwrap();
        let holder = pos_db::handheld::ticket_claimed_by(&till.db.lock().unwrap(), event);
        assert_eq!(holder.unwrap(), (moved == "-119 seconds").then_some(h.id));
    }
    at_till().await.unwrap();
    assert_eq!(printer.settle(1).await.len(), 1);
    assert_eq!(claim(&h), Ok(true), "the handheld drops its job");
    assert_eq!(at_till().await, Err("already_printed".into()));
}

/// A handheld paired again still owns its sales: it hears that the till
/// printed the original, and its own late print is recorded (R5).
#[tokio::test]
async fn a_handheld_paired_again_keeps_its_originals() {
    let (till, h) = Till::charging().await;
    let mut events = Vec::new();
    for number in [5, 6] {
        let order = table(&till, &h, number).await;
        let reference = uuid();
        till.intent(&h, &reference, order, 650).await.unwrap();
        events.push(signed(till.result(&h, &reference, approved(650)).await.unwrap()).0);
    }
    let printer = pos_engine_testkit::PrinterSink::start().await;
    till.config().printer_address = Some(printer.addr.clone());
    till.at_till(MANAGER);
    handheld::revoke(&till, h.id).unwrap();
    do_print_missing_original(&till, events[0]).await.unwrap();

    let again = till.handheld(&HARDWARE.to_lowercase(), MANAGER);
    assert_ne!(again.id, h.id);
    let caller = till.caller(&again);
    let claim = handheld::claim_ticket(&till, &caller, events[0]).unwrap();
    assert!(claim.already_printed);
    let late = PrintedRequest {
        printed_at: "2026-12-24T10:00:00Z".into(),
    };
    handheld::ticket_printed(&till, &caller, events[1], &late).unwrap();
    till.at_till(MANAGER);
    let refused = do_print_missing_original(&till, events[1]).await;
    assert_eq!(refused, Err("already_printed".into()));
    let other = till.handheld("V3H-SN:0002", MANAGER);
    let foreign = handheld::claim_ticket(&till, &till.caller(&other), events[0]);
    assert_eq!(foreign.unwrap_err().code, "not_found");
}

/// A card charged after a manager closed the payment as not charged: listed
/// until a manager takes note, whatever is cleaned up (R6).
#[tokio::test]
async fn a_conflict_is_listed_until_a_manager_takes_note() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h, 5).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    let list = || {
        till.at_till(MANAGER);
        let open = handheld::open_payments(&till).unwrap();
        let count = handheld::status_for_admin(&till).unwrap().open_payments;
        assert_eq!(usize::try_from(count).unwrap(), open.len());
        till.lock_till();
        open
    };
    let open = list();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].state, OpenPaymentState::InProgress);
    assert_eq!((open[0].order_id, open[0].amount_cents), (order, 650));
    assert_eq!(open[0].user_name, "Carl");
    assert_eq!(open[0].table_label, "5");
    let id = open[0].payment_id;

    let unknown = CardResult::Unknown {
        detail: String::new(),
    };
    till.result(&h, &reference, unknown).await.unwrap();
    assert_eq!(list()[0].state, OpenPaymentState::Unknown);
    resolve_by_hand(&till, &reference, ManualEftOutcome::Declined);
    assert_eq!(list(), Vec::new());
    till.result(&h, &reference, approved(650)).await.unwrap();
    let open = list();
    assert_eq!(open[0].state, OpenPaymentState::Conflict);
    assert_eq!(open[0].provider_reference.as_deref(), Some("WL-1"));

    // Months later, after every clean-up.
    {
        let db = till.db.lock().unwrap();
        db.execute_batch("UPDATE handheld_requests SET created_at = datetime('now', '-400 days')")
            .unwrap();
        pos_db::handheld::give_up_waiting(&db).unwrap();
        pos_db::handheld::prune_requests(&db).unwrap();
    }
    assert_eq!(list(), open);

    till.at_till(MANAGER);
    let note = |id, pin| handheld::acknowledge_conflict(&till, id, pin);
    assert_eq!(note(id, "0000"), Err("pin_wrong".into()));
    assert_eq!(note(id + 1, PIN), Err("not_found".into()));
    assert_eq!(list(), open);
    till.at_till(MANAGER);
    note(id, PIN).unwrap();
    note(id, PIN).unwrap();
    assert_eq!(list(), Vec::new());
    // Told again by the handheld: noted already.
    till.result(&h, &reference, approved(650)).await.unwrap();
    assert_eq!(list(), Vec::new());
    let by = till.text("SELECT acknowledged_by_insz FROM handheld_conflict_acks");
    assert_eq!(by.as_deref(), Some(MANAGER));
}

#[tokio::test]
async fn an_approved_payment_without_its_sale_is_listed() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h, 5).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    let unknown = CardResult::Unknown {
        detail: String::new(),
    };
    till.result(&h, &reference, unknown).await.unwrap();
    let approved = ManualEftOutcome::Approved {
        terminal_reference: "J-9".into(),
        card_type: ManualCardKind::Credit,
        brand: None,
    };
    resolve_by_hand(&till, &reference, approved);
    till.at_till(MANAGER);
    let open = handheld::open_payments(&till).unwrap();
    assert_eq!(open[0].state, OpenPaymentState::ApprovedUnsold);
}

#[tokio::test]
async fn an_intent_is_refused_before_any_charge() {
    let till = Till::new().await;
    let h = till.handheld(HARDWARE, CASHIER);
    let order = table(&till, &h, 5).await;
    let refused = async |expected: &str, cents: i64| {
        let intent = till.intent(&h, &uuid(), order, cents).await;
        assert_eq!(code(intent), expected);
    };
    refused("payment_disabled", 650).await;
    // Stored without the acceptance (an older build, a hand edit).
    let set = |provider, accept| {
        let db = till.db.lock().unwrap();
        pos_db::handheld::set_provider(&db, provider, accept).unwrap();
    };
    set("worldline_tap", false);
    refused("softpos_unvalidated", 650).await;
    if !cfg!(feature = "handheld-simulator") {
        set("simulator", true);
        refused("payment_disabled", 650).await;
    }
    set("worldline_tap", true);
    refused("amount_changed|amount=650", 600).await;
    till.set_training(true);
    refused("handheld_training", 650).await;
    till.set_training(false);
    till.fdm_up(false);
    refused(
        "fdm|detail=FDM not connected - cannot complete transaction",
        650,
    )
    .await;
    till.fdm_up(true);
    let intent = till.intent(&h, "not-a-uuid", order, 650).await;
    assert_eq!(code(intent), "bad_request");
    assert_eq!(
        code(till.intent(&h, &uuid(), 77, 650).await),
        "order_not_open"
    );

    // The FDM owes an answer: nothing could be signed after the charge.
    till.fdm.lose_first("signOrder");
    till.send(&h, 6, &[line(SAKE, 1)]).await;
    let intent = till.intent(&h, &uuid(), order, 650).await;
    assert!(code(intent).starts_with("fdm|"));
    till.send(&h, 6, &[]).await;

    // The day before is still open.
    till.db
        .lock()
        .unwrap()
        .execute("UPDATE booking_periods SET booking_date = '2020-01-01'", [])
        .unwrap();
    refused("previous_day_open", 650).await;
    assert_eq!(till.count("SELECT COUNT(*) FROM eft_payments"), 0);
}

#[tokio::test]
async fn one_payment_at_a_time_per_device_and_per_order() {
    let (till, h) = Till::charging().await;
    let other = till.handheld("V3H-SN:0002", CASHIER);
    let (five, six) = (table(&till, &h, 5).await, table(&till, &h, 6).await);
    let reference = uuid();
    till.intent(&h, &reference, five, 650).await.unwrap();
    assert_eq!(
        code(till.intent(&h, &uuid(), six, 650).await),
        "device_payment_open"
    );
    assert_eq!(
        code(till.intent(&other, &uuid(), five, 650).await),
        "eft_pending"
    );
    // The reference of another device, another order or another amount.
    for (h, order, cents) in [(&other, five, 650), (&h, six, 650), (&h, five, 600)] {
        let intent = till.intent(h, &reference, order, cents).await;
        assert_eq!(code(intent), "request_reused");
    }
    // Another device neither reads nor reports it.
    let read = handheld::payment(&till, &till.caller(&other), &reference);
    assert_eq!(code(read), "not_found");
    let reported = till.result(&other, &reference, approved(650)).await;
    assert_eq!(code(reported), "not_found");
    let reported = till.result(&other, &reference, not_sent()).await;
    assert_eq!(code(reported), "not_found");
    assert_eq!(till.payment_status(&reference).as_deref(), Some("sent"));

    // Each device its own table at the same time.
    let second = uuid();
    till.intent(&other, &second, six, 650).await.unwrap();
    signed(till.result(&other, &second, approved(650)).await.unwrap());
    signed(till.result(&h, &reference, approved(650)).await.unwrap());
    assert_eq!(till.sales(), 2);
}

fn not_sent() -> CardResult {
    CardResult::NotSent {
        detail: "given up".into(),
    }
}

#[tokio::test]
async fn a_payment_that_failed_frees_the_table() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h, 5).await;
    let outcomes = [
        (CardResult::Cancelled, PaymentStatus::Cancelled),
        (not_sent(), PaymentStatus::NotSent),
        (
            CardResult::Declined {
                reason: "no funds".into(),
            },
            PaymentStatus::Declined,
        ),
    ];
    for (result, status) in outcomes {
        let reference = uuid();
        till.intent(&h, &reference, order, 650).await.unwrap();
        for _ in 0..2 {
            let reply = till.result(&h, &reference, result.clone()).await.unwrap();
            assert_eq!((reply.status, reply.sale), (status, SaleState::NotNeeded));
        }
        // The reference launched once: never again.
        let again = till.intent(&h, &reference, order, 650).await;
        assert_eq!(code(again), "payment_void");
        assert_eq!(busy(&till, &h, 5), None);
    }
    assert_eq!(till.sales(), 0);
}

#[tokio::test]
async fn an_unknown_outcome_blocks_the_table_until_it_is_known() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h, 5).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    let detail = "no answer".to_string();
    let reply = till
        .result(&h, &reference, CardResult::Unknown { detail })
        .await
        .unwrap();
    assert_eq!(reply.status, PaymentStatus::Unknown);
    assert_eq!(reply.sale, SaleState::NotNeeded);
    assert_eq!(busy(&till, &h, 5), Some(TableBusy::PaymentUnknown));
    assert_eq!(
        code(till.intent(&h, &uuid(), order, 650).await),
        "eft_pending"
    );
    till.at_till(MANAGER);
    let cash = do_checkout(&till, order, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert_eq!(cash.error.as_deref(), Some("eft_pending"));
    // Another table can be charged meanwhile, and the answer still comes.
    let other = table(&till, &h, 6).await;
    till.intent(&h, &uuid(), other, 650).await.unwrap();
    signed(till.result(&h, &reference, approved(650)).await.unwrap());
}

#[tokio::test]
async fn an_approval_of_another_amount_is_left_to_a_manager() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h, 5).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    let reply = till.result(&h, &reference, approved(600)).await.unwrap();
    assert_eq!(reply.status, PaymentStatus::Unknown);
    assert_eq!(till.sales(), 0);
    let detail = till.text("SELECT detail FROM eft_payments").unwrap();
    assert!(detail.contains("differs"), "{detail}");
}

#[tokio::test]
async fn lines_added_at_the_till_during_the_tap_need_a_second_payment() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h, 5).await;
    let first = uuid();
    till.intent(&h, &first, order, 650).await.unwrap();
    // The till can add, not take away, not cash.
    till.till_adds(5, MAKI, 1);
    till.at_till(MANAGER);
    let sake_line = till.count("SELECT id FROM order_lines WHERE menu_item_id = 1");
    assert_eq!(
        do_remove_order_line(&till, sake_line),
        Err("eft_edit_pending".into())
    );
    assert!(do_update_order_line_quantity(&till, sake_line, 2).is_err());
    let cash = do_checkout(&till, order, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert_eq!(cash.error.as_deref(), Some("eft_pending"));
    till.lock_till();

    for _ in 0..2 {
        let reply = till.result(&h, &first, approved(650)).await.unwrap();
        assert_eq!(reply.status, PaymentStatus::Approved);
        assert_eq!(reply.sale, SaleState::Remaining { due_cents: 1202 });
    }
    let read = handheld::payment(&till, &till.caller(&h), &first).unwrap();
    assert_eq!(read.sale, SaleState::Remaining { due_cents: 1202 });
    let shown = handheld::table_order(&till, &till.caller(&h), 5).unwrap();
    let shown = shown.order.unwrap();
    assert_eq!((shown.paid_cents, shown.due_cents), (650, 1202));

    let second = uuid();
    assert_eq!(
        code(till.intent(&h, &second, order, 1852).await),
        "amount_changed|amount=1202"
    );
    till.intent(&h, &second, order, 1202).await.unwrap();
    // The first one repeated while the second is on its way: not lost.
    let waiting = till.result(&h, &first, approved(650)).await.unwrap();
    assert!(matches!(waiting.sale, SaleState::Pending { code } if code.code == "eft_pending"));
    let (event, _) = signed(till.result(&h, &second, approved(1202)).await.unwrap());
    let (repeated, _) = signed(till.result(&h, &first, approved(650)).await.unwrap());
    assert_eq!(event, repeated);
    assert_eq!(till.sales(), 1);
    let sent = &till.requests("signSale")[0];
    assert_eq!(sent["financials"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn the_till_has_the_table_open_during_the_tap() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h, 5).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    till.at_till(MANAGER);
    pos_engine::commands::session::do_set_active_order(&till, Some(order)).unwrap();
    signed(till.result(&h, &reference, approved(650)).await.unwrap());

    // The sale is signed while the screen still shows the order.
    let added = pos_engine::commands::order::do_add_order_line(
        &till,
        pos_engine::commands::order::AddOrderLineInput {
            order_id: order,
            menu_item_id: SAKE,
            quantity: 1,
            modifiers_json: None,
            unit_price_cents: None,
        },
    );
    assert_eq!(added.unwrap_err(), "order_not_open");
    let cash = do_checkout(&till, order, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(!cash.success);
    assert_eq!(till.sales(), 1);
}

#[tokio::test]
async fn an_approval_after_a_manager_declined_is_a_conflict() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h, 5).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    let detail = "app killed".to_string();
    till.result(&h, &reference, CardResult::Unknown { detail })
        .await
        .unwrap();
    resolve_by_hand(&till, &reference, ManualEftOutcome::Declined);
    for _ in 0..2 {
        let reply = till.result(&h, &reference, approved(650)).await.unwrap();
        assert_eq!(reply.status, PaymentStatus::Declined);
        assert!(
            matches!(reply.sale, SaleState::Blocked { code } if code.code == "payment_conflict")
        );
    }
    let read = handheld::payment(&till, &till.caller(&h), &reference).unwrap();
    assert!(matches!(read.sale, SaleState::Blocked { .. }));
    let kept = till
        .text("SELECT conflict_json FROM handheld_payments")
        .unwrap();
    assert!(kept.contains("WL-1"), "{kept}");
    assert_eq!(till.sales(), 0);
}

#[tokio::test]
async fn a_payment_approved_by_hand_is_sold_from_either_side() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h, 5).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    // The till's terminal is not asked about it.
    let id = till.count("SELECT id FROM eft_payments");
    till.at_till(MANAGER);
    assert_eq!(do_eft_check(&till, id).await.unwrap().status, "sent");
    let detail = "app killed".to_string();
    till.result(&h, &reference, CardResult::Unknown { detail })
        .await
        .unwrap();
    till.at_till(MANAGER);
    assert_eq!(do_eft_check(&till, id).await.unwrap().status, "unknown");
    resolve_by_hand(
        &till,
        &reference,
        ManualEftOutcome::Approved {
            terminal_reference: "J-9".into(),
            card_type: ManualCardKind::Credit,
            brand: Some("visa".into()),
        },
    );
    let (_, ticket) = signed(till.result(&h, &reference, approved(650)).await.unwrap());
    assert_ne!(ticket, Vec::<u8>::new());
    // The first stored answer wins: the manager's.
    assert_eq!(
        till.requests("signSale")[0]["financials"][0]["reference"],
        "J-9"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_same_result_twice_at_once_signs_one_sale() {
    let (till, h) = Till::charging().await;
    let till = Arc::new(till);
    let order = table(&till, &h, 5).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    let tasks: Vec<_> = (0..5)
        .map(|_| {
            let (till, h, reference) = (Arc::clone(&till), h.clone(), reference.clone());
            tokio::spawn(async move { till.result(&h, &reference, approved(650)).await })
        })
        .collect();
    let mut events = Vec::new();
    for task in tasks {
        events.push(signed(task.await.unwrap().unwrap()));
    }
    events.dedup();
    assert_eq!(events.len(), 1);
    assert_eq!(till.fdm.sent_op("signSale").len(), 1);
}

#[tokio::test]
async fn an_approved_payment_waits_for_the_training_and_the_overdue_day_to_end() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h, 5).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    let pending = |reply: pos_lan_types::PaymentReply| match reply.sale {
        SaleState::Pending { code } => code.code,
        other => panic!("{other:?}"),
    };
    till.set_training(true);
    let reply = till.result(&h, &reference, approved(650)).await.unwrap();
    assert_eq!(pending(reply), "handheld_training");
    till.set_training(false);
    let date = |date: &str| {
        let db = till.db.lock().unwrap();
        db.execute("UPDATE booking_periods SET booking_date = ?1", [date])
            .unwrap();
    };
    let today = till
        .text("SELECT booking_date FROM booking_periods")
        .unwrap();
    date("2020-01-01");
    let reply = till.result(&h, &reference, approved(650)).await.unwrap();
    assert_eq!(pending(reply), "previous_day_open");
    date(&today);
    signed(till.result(&h, &reference, approved(650)).await.unwrap());
    assert_eq!(till.sales(), 1);
}

#[tokio::test]
async fn a_cashier_who_lost_the_right_blocks_the_sale_and_the_till_signs_it() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h, 5).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    till.set_role(CASHIER, pos_core::user::UserRole::Waiter);
    let reply = till.result(&h, &reference, approved(650)).await.unwrap();
    assert!(matches!(reply.sale, SaleState::Blocked { code } if code.code == "forbidden"));

    till.at_till(MANAGER);
    let id = till.count("SELECT id FROM eft_payments");
    let part = pos_engine::commands::checkout::PaymentPart::terminal(650, id);
    let sold = pos_engine::commands::checkout::do_checkout_split(&till, order, &[part], None)
        .await
        .unwrap();
    assert!(sold.success, "{:?}", sold.error);
    let device = till.config().device_id.clone();
    assert_eq!(till.requests("signSale")[0]["deviceId"], device.as_str());
    signed(till.result(&h, &reference, approved(650)).await.unwrap());
}

#[tokio::test]
async fn long_or_odd_provider_texts_are_cut_and_no_card_number_is_kept() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h, 5).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    let result = CardResult::Approved {
        amount_cents: 650,
        card_type: CardType::Unknown,
        brand: Some("é".repeat(5000)),
        provider_reference: Some("r".repeat(5000)),
        authorisation_code: Some("  ".into()),
        masked_pan: Some("5413330089010434".into()),
    };
    signed(till.result(&h, &reference, result).await.unwrap());
    let kept = "SELECT masked_pan || '|' || length(brand) || '|' || length(terminal_reference)
                || '|' || (authorisation_code IS NULL) FROM eft_payments";
    assert_eq!(till.text(kept).unwrap(), "****0434|200|200|1");
}
