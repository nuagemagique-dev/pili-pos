//! Several bar / kitchen printers (`commands/slip_printers.rs`): each slip
//! carries only the products of its printer, one printer down never holds up
//! the others, and what did not come out can be printed again. Nothing here
//! changes a signed event.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::*;

use pos_core::config::{PaperWidth, SlipLanguage};
use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::bar_slip::SlipOutcome;
use pos_engine::commands::errors;
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order, do_set_line_note,
};
use pos_engine::commands::print::do_check_kitchen_printer;
use pos_engine::commands::slip_printers::{
    FailedSlip, SlipPrinter, SlipPrinterStatus, SlipPrinters, SlipRoute, do_check_slip_printers,
    do_dismiss_failed_slip, do_get_slip_printers, do_list_failed_slips, do_reprint_failed_slip,
    do_set_slip_printers,
};
use pos_engine::commands::table_transfer::do_transfer_table;
use pos_engine::commands::tables::do_sign_table_order;

const MANAGER: &str = "12345678958";
const WAITER: &str = "85073100155";
/// Nothing listens there.
const DEAD: &str = "127.0.0.1:1";

/// Products: 1 Sake (drinks), 2 Maki (sushi), 3 Edamame (sushi, but made at
/// the bar), 4 Mochi (desserts, no route).
async fn app(fdm: &LossyFdm) -> TestApp {
    let app = TestApp::new().await;
    app.use_lossy_fdm(fdm);
    app.login_as(MANAGER, UserRole::Admin);
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1), (2, 1, 1), (3, 2, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, kitchen_printer, sort_order, active) VALUES
                (1, 1, 650, 'A', 1, 0, 1),
                (2, 2, 1200, 'B', 1, 0, 1),
                (3, 2, 500, 'B', 1, 1, 1),
                (4, 3, 400, 'B', 1, 0, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value) VALUES
                ('menu_item', 1, 'name', 'fr', 'Sake'),
                ('menu_item', 2, 'name', 'fr', 'Maki saumon'),
                ('menu_item', 3, 'name', 'fr', 'Edamame'),
                ('menu_item', 4, 'name', 'fr', 'Mochi');",
        )
        .unwrap();
    app
}

fn list(bar: &str, sushi: &str) -> SlipPrinters {
    let printer = |id, name: &str, address: &str| SlipPrinter {
        id,
        name: name.into(),
        address: address.into(),
        paper_mm: PaperWidth::Mm80,
        language: SlipLanguage::Ticket,
    };
    SlipPrinters {
        printers: vec![printer(1, "Bar", bar), printer(2, "Sushi", sushi)],
        categories: vec![
            SlipRoute {
                id: 1,
                printer_id: 1,
            },
            SlipRoute {
                id: 2,
                printer_id: 2,
            },
        ],
        products: vec![SlipRoute {
            id: 3,
            printer_id: 1,
        }],
    }
}

fn table_order(app: &TestApp, table: i32, items: &[i64]) -> (i64, Vec<i64>) {
    let order = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::DineIn,
            table_number: Some(table),
            user_insz: MANAGER.into(),
        },
    )
    .unwrap()
    .id;
    let lines = items
        .iter()
        .map(|item| {
            do_add_order_line(
                &app.state,
                AddOrderLineInput {
                    order_id: order,
                    menu_item_id: *item,
                    quantity: 1,
                    modifiers_json: None,
                    unit_price_cents: None,
                },
            )
            .unwrap()
            .id
        })
        .collect();
    (order, lines)
}

fn has(slip: &str, names: &[&str]) -> Vec<bool> {
    names.iter().map(|n| slip.contains(n)).collect()
}

const ALL: [&str; 4] = ["Sake", "Maki saumon", "Edamame", "Mochi"];

#[tokio::test]
async fn each_printer_gets_only_its_products() {
    let fdm = LossyFdm::start().await;
    let app = app(&fdm).await;
    let (ticket, bar, sushi) = tokio::join!(
        PrinterSink::start(),
        PrinterSink::start(),
        PrinterSink::start()
    );
    app.set_printer(&ticket.addr);
    do_set_slip_printers(&app.state, list(&bar.addr, &sushi.addr)).unwrap();

    let (order, _) = table_order(&app, 4, &[1, 2, 3, 4]);
    assert_eq!(
        do_sign_table_order(&app.state, order).await.unwrap(),
        SlipOutcome::Printed
    );
    let at_bar = bar.settle_slips(1).await;
    let at_sushi = sushi.settle_slips(1).await;
    assert_eq!((at_bar.len(), at_sushi.len()), (1, 1));
    // The product's own route wins; no route goes to the first printer.
    assert_eq!(has(&at_bar[0], &ALL), [true, false, true, true]);
    assert_eq!(has(&at_sushi[0], &ALL), [false, true, false, false]);
    assert_eq!(ticket.bar_slips(), Vec::<String>::new());
    assert_eq!(
        do_list_failed_slips(&app.state).unwrap(),
        Vec::<FailedSlip>::new()
    );
    // One signed order, whatever the number of slips.
    let signed = app
        .fiscal_events()
        .iter()
        .filter(|e| e.order_id == Some(order))
        .count();
    assert_eq!(signed, 1);
}

#[tokio::test]
async fn an_empty_list_keeps_the_single_printer() {
    let fdm = LossyFdm::start().await;
    let app = app(&fdm).await;
    let ticket = PrinterSink::start().await;
    app.set_printer(&ticket.addr);
    let (order, _) = table_order(&app, 4, &[1, 2]);
    assert_eq!(
        do_sign_table_order(&app.state, order).await.unwrap(),
        SlipOutcome::Printed
    );
    let slips = ticket.settle_slips(1).await;
    assert_eq!(slips.len(), 1);
    assert_eq!(has(&slips[0], &ALL), [true, true, false, false]);
    assert_eq!(
        do_check_slip_printers(&app.state).await.unwrap(),
        Vec::<SlipPrinterStatus>::new()
    );
}

#[tokio::test]
async fn a_printer_down_does_not_stop_the_other_and_its_slip_prints_later() {
    let fdm = LossyFdm::start().await;
    let app = app(&fdm).await;
    let bar = PrinterSink::start().await;
    do_set_slip_printers(&app.state, list(&bar.addr, DEAD)).unwrap();
    assert_eq!(do_check_kitchen_printer(&app.state).await, Ok(Some(false)));
    let states = do_check_slip_printers(&app.state).await.unwrap();
    assert_eq!(
        states
            .iter()
            .map(|s| (s.name.as_str(), s.connected))
            .collect::<Vec<_>>(),
        [("Bar", true), ("Sushi", false)]
    );

    let (order, _) = table_order(&app, 4, &[1, 2]);
    assert_eq!(
        do_sign_table_order(&app.state, order).await.unwrap(),
        SlipOutcome::Failed
    );
    assert_eq!(bar.settle_slips(1).await.len(), 1);
    // A waiter sees it and prints it again.
    app.login_as(WAITER, UserRole::Waiter);
    let failed = do_list_failed_slips(&app.state).unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].printer_name, "Sushi");
    assert!(failed[0].label.contains('4'), "{:?}", failed[0]);

    // Still down: it stays on the list, under the same id.
    assert_eq!(
        do_reprint_failed_slip(&app.state, failed[0].id).await,
        Ok(SlipOutcome::Failed)
    );
    assert_eq!(do_list_failed_slips(&app.state).unwrap(), failed);

    // Replaced by another printer: it goes to the new address.
    let sushi = PrinterSink::start().await;
    app.login_as(MANAGER, UserRole::Admin);
    do_set_slip_printers(&app.state, list(&bar.addr, &sushi.addr)).unwrap();
    assert_eq!(
        do_reprint_failed_slip(&app.state, failed[0].id).await,
        Ok(SlipOutcome::Printed)
    );
    let slips = sushi.settle_slips(1).await;
    assert_eq!(slips.len(), 1);
    assert!(slips[0].contains("REIMPRESSION"));
    assert_eq!(has(&slips[0], &ALL), [false, true, false, false]);
    assert_eq!(
        do_list_failed_slips(&app.state).unwrap(),
        Vec::<FailedSlip>::new()
    );
    // A second tap prints nothing.
    assert_eq!(
        do_reprint_failed_slip(&app.state, failed[0].id).await,
        Ok(SlipOutcome::NothingToPrint)
    );
}

#[tokio::test]
async fn two_names_on_one_printer_give_two_slips() {
    let fdm = LossyFdm::start().await;
    let app = app(&fdm).await;
    let both = PrinterSink::start().await;
    do_set_slip_printers(&app.state, list(&both.addr, &both.addr)).unwrap();
    let (order, _) = table_order(&app, 4, &[1, 2]);
    assert_eq!(
        do_sign_table_order(&app.state, order).await.unwrap(),
        SlipOutcome::Printed
    );
    let slips = both.settle_slips(2).await;
    assert_eq!(slips.len(), 2);
    assert_eq!(has(&slips[0], &ALL), [true, false, false, false]);
    assert_eq!(has(&slips[1], &ALL), [false, true, false, false]);
}

#[tokio::test]
async fn a_failed_slip_can_be_dismissed() {
    let fdm = LossyFdm::start().await;
    let app = app(&fdm).await;
    app.set_printer(DEAD);
    let (order, _) = table_order(&app, 4, &[1]);
    assert_eq!(
        do_sign_table_order(&app.state, order).await.unwrap(),
        SlipOutcome::Failed
    );
    let failed = do_list_failed_slips(&app.state).unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].printer_name, "");
    do_dismiss_failed_slip(&app.state, failed[0].id).unwrap();
    assert_eq!(
        do_list_failed_slips(&app.state).unwrap(),
        Vec::<FailedSlip>::new()
    );
}

#[tokio::test]
async fn a_note_goes_to_the_product_s_printer_and_a_move_to_those_of_the_order() {
    let fdm = LossyFdm::start().await;
    let app = app(&fdm).await;
    let (bar, sushi) = tokio::join!(PrinterSink::start(), PrinterSink::start());
    do_set_slip_printers(&app.state, list(&bar.addr, &sushi.addr)).unwrap();
    let (order, lines) = table_order(&app, 4, &[2]);
    do_sign_table_order(&app.state, order).await.unwrap();
    assert_eq!(sushi.settle_slips(1).await.len(), 1);

    assert_eq!(
        do_set_line_note(&app.state, lines[0], Some("sans wasabi".into())).await,
        Ok(SlipOutcome::Printed)
    );
    let slips = sushi.settle_slips(2).await;
    assert_eq!(slips.len(), 2);
    assert!(slips[1].contains("sans wasabi"));

    do_transfer_table(&app.state, order, 7).await.unwrap();
    assert_eq!(sushi.settle_slips(3).await.len(), 3);
    assert_eq!(bar.bar_slips(), Vec::<String>::new());
}

#[tokio::test]
async fn a_printer_set_to_chinese_prints_the_menu_s_chinese_names() {
    let fdm = LossyFdm::start().await;
    let app = app(&fdm).await;
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT INTO translations (entity_type, entity_id, field, lang, value) VALUES
                ('menu_item', 1, 'name', 'zh', '清酒'),
                ('menu_item', 2, 'name', 'zh', '三文鱼卷');",
        )
        .unwrap();
    let (bar, sushi) = tokio::join!(PrinterSink::start(), PrinterSink::start());
    let mut printers = list(&bar.addr, &sushi.addr);
    printers.printers[1].language = SlipLanguage::Both;
    printers.products.clear();
    do_set_slip_printers(&app.state, printers).unwrap();

    // Edamame has no Chinese name; the note is a quick note.
    let (order, lines) = table_order(&app, 4, &[1, 2, 3]);
    do_set_line_note(&app.state, lines[1], Some("Sans wasabi".into()))
        .await
        .unwrap();
    do_sign_table_order(&app.state, order).await.unwrap();
    let at_sushi = sushi.settle_slips(1).await;
    for expected in [
        "三文鱼卷",
        "Maki saumon",
        "不要芥末",
        " / Sans wasabi",
        "1 x Edamame",
        "点菜单",
        " BON DE COMMANDE",
    ] {
        assert!(
            at_sushi[0].contains(expected),
            "{expected} missing:\n{}",
            at_sushi[0]
        );
    }
    assert!(!at_sushi[0].contains('?'), "{}", at_sushi[0]);
    // The bar keeps the ticket language, and so does the signed order.
    let at_bar = bar.settle_slips(1).await;
    assert!(at_bar[0].contains("1 x Sake") && !at_bar[0].contains("清酒"));
    for event in app.fiscal_events() {
        assert!(!format!("{event:?}").contains("三文鱼"));
    }
}

#[tokio::test]
async fn only_a_manager_changes_the_list() {
    let fdm = LossyFdm::start().await;
    let app = app(&fdm).await;
    let wanted = list("10.0.0.5", "10.0.0.6");
    assert_eq!(
        do_set_slip_printers(&app.state, wanted.clone()),
        Ok(wanted.clone())
    );
    app.login_as(WAITER, UserRole::Waiter);
    assert_eq!(do_get_slip_printers(&app.state), Ok(wanted));
    let refused = do_set_slip_printers(&app.state, SlipPrinters::default()).unwrap_err();
    assert!(refused.starts_with(errors::FORBIDDEN), "{refused}");
    app.logout();
    assert!(do_list_failed_slips(&app.state).is_err());
}
