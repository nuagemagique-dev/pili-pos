//! A copy (event C) is the paper of its original, plus the word COPIE and
//! the copy's own control data (POS description v2.2 §1.8), whatever
//! changed since: the order, the prices, the shop, the user, the software.
//! The same for a report the printer missed: it can be printed again.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_core::user::UserRole;
use pos_engine::commands::bill_split::{BillUnits, do_start_bill_split};
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::copy::{CopyResult, do_copy_ticket};
use pos_engine::commands::delivery::PaperOutcome;
use pos_engine::commands::errors;
use pos_engine::commands::financial::DrawerAfter;
use pos_engine::commands::invoice::do_sign_invoice_fiscal;
use pos_engine::commands::order::do_list_order_lines;
use pos_engine::commands::report::{
    ReportResult, close_overdue_day, do_generate_user_x_report, do_generate_x_report,
    do_generate_z_report, do_list_z_reports,
};
use pos_engine_testkit::acts::{Act, OPERATOR, act, add_line, money, prepare, table_order};
use pos_engine_testkit::devices::{DEAD_PRINTER, PrinterSink, Stopped};
use pos_engine_testkit::fdm_drop::LossyFdm;
use pos_engine_testkit::harness::TestApp;
use pos_print::render::one_line;

async fn app() -> (TestApp, LossyFdm, PrinterSink) {
    let fdm = LossyFdm::start().await;
    let app = TestApp::new().await;
    app.use_lossy_fdm(&fdm);
    app.login_as(OPERATOR, UserRole::Admin);
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    (app, fdm, printer)
}

/// Another week: a new version, a new name and language on the shop, users
/// and products renamed, other prices, and one more dish on `order`.
fn everything_changes(app: &mut TestApp, order: Option<i64>) {
    if let Some(order) = order {
        add_line(app, order);
    }
    app.state.identity = pos_fiscal::identity::SoftwareIdentity::new("pili-pos/9.9.9").unwrap();
    {
        let mut config = app.state.config.lock().unwrap();
        config.restaurant_name = "Changed shop".into();
        config.restaurant_address = "Changed street 1".into();
        config.restaurant_est_no = "2999999964".into();
        config.language = "nl".into();
    }
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "UPDATE users SET name = 'Changed user';
             UPDATE menu_items SET price_cents = 9900, vat_code = 'A';
             UPDATE translations SET value = 'Changed product';",
        )
        .unwrap();
}

/// The papers printed after the first `before` ones.
async fn new_papers(printer: &PrinterSink, before: usize, count: usize) -> Vec<String> {
    for _ in 0..60 {
        if printer.rendered().len() >= before + count {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let papers = printer.rendered().split_off(before);
    assert_eq!(papers.len(), count, "{}", papers.join("\n#######\n"));
    papers
}

/// Every line of `original` is on `copy`, as many times; what the copy adds
/// is its own.
fn assert_only_adds_the_copy(what: &str, original: &str, copy: &str) {
    let mut added: Vec<&str> = copy.lines().map(str::trim).collect();
    for line in original.lines().map(str::trim) {
        let at = added.iter().position(|l| *l == line);
        let at = at.unwrap_or_else(|| {
            panic!("{what}: {line:?} is not on the copy\n{original}\n#######\n{copy}")
        });
        added.remove(at);
    }
    added.retain(|l| !l.is_empty() && !l.starts_with(['-', '=', '.']));
    let added = added.join("\n");
    assert!(added.contains("COPIE"), "{what}: {added}");
    assert!(added.contains("Copie etablie le"), "{what}: {added}");
    assert!(
        added.contains("Type d'evenement : C"),
        "{what}: the copy's own control data: {added}"
    );
    for foreign in ["Changed", "9.9.9", "2999999964", "99,00"] {
        assert!(!copy.contains(foreign), "{what}: {foreign}\n{copy}");
    }
}

/// The archived events `(id, type)`, oldest first.
fn events(app: &TestApp) -> Vec<(i64, String)> {
    app.fiscal_events()
        .into_iter()
        .map(|e| (e.id, e.event_type))
        .collect()
}

async fn copy(app: &TestApp, event: i64) -> CopyResult {
    do_copy_ticket(&app.state, event, OPERATOR.into())
        .await
        .unwrap()
}

/// Copy `event`, whose paper was `original`, after everything changed.
async fn the_copy_is_its_original(
    what: &str,
    app: &TestApp,
    printer: &PrinterSink,
    event: i64,
    original: &str,
) {
    let before = printer.rendered().len();
    let copied = copy(app, event).await;
    assert!(copied.success, "{what}: {:?}", copied.error);
    let paper = new_papers(printer, before, 1).await.remove(0);
    assert_only_adds_the_copy(what, original, &paper);
}

#[tokio::test]
async fn a_copy_is_the_paper_of_its_original_whatever_changed_since() {
    for what in ["sale", "refund", "pre-bill", "invoice", "x", "user x"] {
        let (mut app, _fdm, printer) = app().await;
        let done = prepare(&app, what).await;
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let before = printer.rendered().len();
        act(&app, &done).await.unwrap();
        let original = new_papers(&printer, before, if what == "sale" { 2 } else { 1 })
            .await
            .into_iter()
            // The kitchen's slip of the sale.
            .find(|p| !p.contains("BON DE COMMANDE"))
            .unwrap();
        let (event, _) = events(&app).pop().unwrap();
        let order = match done {
            Act::PreBill { order } => Some(order),
            _ => None,
        };
        everything_changes(&mut app, order);
        the_copy_is_its_original(what, &app, &printer, event, &original).await;
    }
}

/// One person's bill: its own lines, not the table's.
#[tokio::test]
async fn the_copy_of_a_split_bill_is_that_bill() {
    let (mut app, _fdm, printer) = app().await;
    let table = table_order(&app, 4);
    add_line(&app, table);
    add_line(&app, table);
    let line = do_list_order_lines(&app.state, table).unwrap()[0].id;
    let one = vec![BillUnits {
        line_id: line,
        quantity: 1,
    }];
    let bill = do_start_bill_split(&app.state, table, one).await.unwrap();
    let paid = do_checkout(&app.state, bill.order.id, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert!(paid.success, "{:?}", paid.error);
    printer.settle(1).await;
    let original = printer
        .rendered()
        .into_iter()
        .find(|p| !p.contains("BON DE COMMANDE"))
        .unwrap();
    everything_changes(&mut app, Some(table));
    let event = paid.fiscal_event_id.unwrap();
    the_copy_is_its_original("split bill", &app, &printer, event, &original).await;
}

#[tokio::test]
async fn the_copy_of_a_training_ticket_stays_a_training_ticket() {
    let (mut app, _fdm, printer) = app().await;
    app.state.config.lock().unwrap().training_mode = true;
    let sale = app.sell_cash(1_250).await;
    let original = new_papers(&printer, 0, 2)
        .await
        .into_iter()
        .find(|p| !p.contains("BON DE COMMANDE"))
        .unwrap();
    assert!(original.contains("TRAINING"), "{original}");
    everything_changes(&mut app, None);
    let before = printer.rendered().len();
    let copied = copy(&app, sale).await;
    assert!(copied.success, "{:?}", copied.error);
    let paper = new_papers(&printer, before, 1).await.remove(0);
    for line in original.lines() {
        assert!(paper.contains(line.trim()), "{line:?}\n{paper}");
    }
}

/// A real paper copied while the POS is in training mode: the copy is a
/// training event (label T), and says so (POS description v2.2 §1.5).
#[tokio::test]
async fn a_copy_made_in_training_mode_says_so_on_every_paper() {
    let (app, _fdm, printer) = app().await;
    app.enable_peppol_section();
    let customer = app.save_customer("BE0308357159", "Client Test SRL");
    let sale = app.sell_cash(1_250).await;
    let me = || OPERATOR.to_string();
    let invoice = do_sign_invoice_fiscal(&app.state, vec![sale], customer, me())
        .await
        .unwrap()
        .fiscal_event_id
        .unwrap();
    assert!(
        do_generate_z_report(&app.state, me())
            .await
            .unwrap()
            .success
    );
    let mut originals = vec![sale, invoice];
    originals.extend(events(&app).iter().filter(|e| e.1 == "R").map(|e| e.0));
    assert_eq!(originals.len(), 4, "a sale, an invoice, a Z, a user Z");
    // Their own papers first: the slip, the ticket, the invoice, the two Z.
    new_papers(&printer, 0, 5).await;
    app.state.config.lock().unwrap().training_mode = true;
    for event in originals {
        let before = printer.rendered().len();
        let copied = copy(&app, event).await;
        assert!(copied.success, "{:?}", copied.error);
        let paper = one_line(&new_papers(&printer, before, 1).await[0]);
        for mention in [
            "TRAINING",
            "COPIE",
            "CECI N'EST PAS UN TICKET DE CAISSE T.V.A. VALABLE",
        ] {
            assert!(paper.contains(mention), "{mention}\n{paper}");
        }
    }
}

/// The printer is off at 05:00: the papers of the Z are printed later, both
/// of them, with the amounts of that day.
#[tokio::test]
async fn both_reports_of_a_z_the_printer_missed_can_be_printed_again() {
    let (mut app, _fdm, printer) = app().await;
    app.sell_cash(1_250).await;
    app.sell_cash(2_000).await;
    app.set_printer(DEAD_PRINTER);
    let z = do_generate_z_report(&app.state, OPERATOR.into())
        .await
        .unwrap();
    assert!(z.success, "{:?}", z.error);
    let missed = z.paper.expect("a signed report says what became of it");
    assert!(!missed.printed, "the manager is told it did not print");

    app.set_printer(&printer.addr);
    everything_changes(&mut app, None);
    let listed = do_list_z_reports(&app.state).unwrap().remove(0);
    for (event, title) in [
        (listed.fiscal_event_id, "Z CHIFFRE D'AFFAIRES"),
        (listed.user_fiscal_event_id, "Z UTILISATEURS"),
    ] {
        let before = printer.rendered().len();
        let copied = copy(&app, event.unwrap()).await;
        assert!(copied.success, "{:?}", copied.error);
        assert!(copied.paper.unwrap().printed);
        let paper = one_line(&new_papers(&printer, before, 1).await[0]);
        assert!(paper.contains(title), "{paper}");
        assert!(paper.contains("COPIE"), "{paper}");
        assert!(paper.contains("32,50"), "{paper}");
        assert!(paper.contains("Rapport nr. 1"), "{paper}");
        assert!(!paper.contains("Changed"), "{paper}");
    }
}

/// The two papers of a Z that did print, and their copies.
#[tokio::test]
async fn the_copies_of_a_z_are_its_two_papers() {
    let (mut app, _fdm, printer) = app().await;
    app.sell_cash(1_250).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let before = printer.rendered().len();
    let z = do_generate_z_report(&app.state, OPERATOR.into())
        .await
        .unwrap();
    let on_paper = PaperOutcome {
        printed: true,
        printer_warning: None,
    };
    assert_eq!(z.paper, Some(on_paper));
    let originals = new_papers(&printer, before, 2).await;
    let reports: Vec<i64> = events(&app)
        .into_iter()
        .filter(|(_, t)| t == "R")
        .map(|(id, _)| id)
        .collect();
    everything_changes(&mut app, None);
    for (event, original) in reports.iter().zip(&originals) {
        the_copy_is_its_original("z", &app, &printer, *event, original).await;
    }
}

/// The automatic Z has nobody in front of it: its papers wait in the history.
#[tokio::test]
async fn the_automatic_z_the_printer_missed_can_be_printed_again() {
    let (app, _fdm, printer) = app().await;
    app.sell_cash(1_250).await;
    app.state
        .db
        .lock()
        .unwrap()
        .execute("UPDATE booking_periods SET booking_date = '2026-01-02'", [])
        .unwrap();
    app.set_printer(DEAD_PRINTER);
    assert!(close_overdue_day(&app.state).await.unwrap());
    app.set_printer(&printer.addr);
    let before = printer.rendered().len();
    let listed = do_list_z_reports(&app.state).unwrap().remove(0);
    assert!(copy(&app, listed.fiscal_event_id.unwrap()).await.success);
    let paper = one_line(&new_papers(&printer, before, 1).await[0]);
    assert!(paper.contains("Z CHIFFRE D'AFFAIRES"), "{paper}");
    assert!(paper.contains("12,50"), "{paper}");
}

/// Nothing to print: nothing is signed, and the operator is told.
#[tokio::test]
async fn an_event_without_a_paper_is_not_copied() {
    let (app, fdm, _printer) = app().await;
    assert!(money(&app, 1_000, DrawerAfter::Leave).await.success);
    let clock_in = prepare(&app, "work in").await;
    act(&app, &clock_in).await.unwrap();
    for (event, _) in events(&app) {
        let refused = copy(&app, event).await;
        assert!(!refused.success);
        assert_eq!(
            refused.error.as_deref(),
            Some(errors::COPY_NOTHING_TO_PRINT)
        );
    }
    assert!(fdm.sent_op("signCopy").is_empty());
}

/// The printer took the job, then said it stopped: the operator is told,
/// for a report, an invoice and their copies as for a ticket.
#[tokio::test]
async fn a_printer_that_stopped_is_said_for_every_paper() {
    fn warned(paper: Option<PaperOutcome>) -> Option<String> {
        let paper = paper.unwrap();
        assert!(paper.printed, "the job is in the printer");
        paper.printer_warning
    }
    fn report(r: ReportResult) -> Option<String> {
        assert!(r.success, "{:?}", r.error);
        warned(r.paper)
    }
    for (stopped, code) in [
        (Some(Stopped::PaperEnd), Some("paper_end")),
        (Some(Stopped::CoverOpen), Some("cover_open")),
        (None, None),
    ] {
        let (app, _fdm, printer) = app().await;
        app.enable_peppol_section();
        let customer = app.save_customer("BE0308357159", "Client Test SRL");
        let order = app.order_of(1_200);
        printer.stops(stopped);
        let me = || OPERATOR.to_string();

        let sold = do_checkout(&app.state, order, CheckoutPaymentMethod::Cash)
            .await
            .unwrap();
        assert_eq!(sold.delivery.unwrap().printer_warning.as_deref(), code);
        let sale = sold.fiscal_event_id.unwrap();
        let invoice = do_sign_invoice_fiscal(&app.state, vec![sale], customer, me())
            .await
            .unwrap();
        assert!(invoice.printed);
        assert_eq!(invoice.printer_warning.as_deref(), code, "invoice");
        let x = do_generate_x_report(&app.state, me()).await.unwrap();
        assert_eq!(report(x).as_deref(), code, "x");
        let x = do_generate_user_x_report(&app.state, me()).await.unwrap();
        assert_eq!(report(x).as_deref(), code, "user x");
        let z = do_generate_z_report(&app.state, me()).await.unwrap();
        assert_eq!(report(z).as_deref(), code, "z");
        for event in [
            invoice.fiscal_event_id.unwrap(),
            events(&app).pop().unwrap().0,
        ] {
            let copied = copy(&app, event).await;
            assert_eq!(warned(copied.paper).as_deref(), code, "copy");
        }
        let copied = copy(&app, sale).await;
        assert_eq!(copied.delivery.unwrap().printer_warning.as_deref(), code);
    }
}

/// The FDM was replaced during the day: the report names both, with their
/// first and last event (AM of 29 April 2024, art. 24 and 29 f).
#[tokio::test]
async fn a_report_names_every_fdm_of_its_period() {
    let (app, _fdm, printer) = app().await;
    app.sell_cash(1_250).await;
    // The FDM's own id: the suite also runs against another FDM.
    let present: String = {
        let conn = app.state.db.lock().unwrap();
        conn.execute_batch(
            "DROP TRIGGER fiscal_events_no_rewrite;
             UPDATE fiscal_events SET
                 fdm_response_json = replace(fdm_response_json, fdm_id, 'OLD00000009');",
        )
        .unwrap();
        let id = conn
            .query_row("SELECT fdm_id FROM fiscal_events LIMIT 1", [], |r| r.get(0))
            .unwrap();
        conn.execute("UPDATE fiscal_events SET fdm_id = 'OLD00000009'", [])
            .unwrap();
        id
    };
    app.sell_cash(700).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let before = printer.rendered().len();
    let x = do_generate_x_report(&app.state, OPERATOR.into())
        .await
        .unwrap();
    assert!(x.success, "{:?}", x.error);
    let paper = &new_papers(&printer, before, 1).await[0];
    for fdm in ["OLD00000009", present.as_str()] {
        assert!(paper.contains(fdm), "{fdm}\n{paper}");
    }
}
