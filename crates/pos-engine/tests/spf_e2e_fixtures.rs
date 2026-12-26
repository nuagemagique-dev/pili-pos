//! SPF Finances Basic Set v1.8, replayed from the official fixtures.
//!
//! Each test:
//!
//! 1. seeds the manual's predefined products (`seed_spf_test.sql`);
//! 2. builds the order from the fixture's `GQL-Variables.json`
//!    (products and quantities only) through the same command the UI
//!    uses (`do_add_order_line`), so prices, VAT labels and
//!    departments come from the catalogue;
//! 3. runs the real `do_*` command against a mock FDM that replays the
//!    fixture's response;
//! 4. compares the request pili-pos built with the fixture, field by
//!    field (the "Champs à vérifier" of manual §IV).
//!
//! Business fields (products, quantities, prices, VAT, totals,
//! payments, cost-center type, referenced tickets, ticket medium) must
//! be equal. Identification fields that belong to the installation
//! (posId, deviceId, ticket number, dates, …) are checked for format
//! only. Names are free text and checked for presence.
//!
//! A difference that is intended is listed in the test with its reason
//! (`Deviation`); an unlisted difference fails the test, and so does a
//! listed one that no longer occurs.
//!
//! With `UC_EVIDENCE_DIR` set, each test writes the archived request and
//! response plus a `<UC>_check.json` comparison report for the dossier
//! (`scripts/capture_uc_evidence.sh`).

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::*;
use serde_json::{Value, json};

use pos_core::order::OrderType;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::copy::do_copy_ticket;
use pos_engine::commands::financial::{
    DrawerAfter, MoneyDirection, do_money_in_out, do_open_drawer_fiscal,
};
use pos_engine::commands::invoice::{
    B2bCustomerInput, do_save_b2b_customer, do_sign_invoice_fiscal,
};
use pos_engine::commands::order::{AddOrderLineInput, do_add_order_line};
use pos_engine::commands::payment_correction::do_correct_payment;
use pos_engine::commands::refund::{RefundItem, do_refund_checkout};
use pos_engine::commands::scale::{ScaleWeighInput, do_scale_start_weighing};
use pos_engine::commands::social::{do_work_in, do_work_out};
use pos_engine::commands::table_transfer::do_transfer_table;
use pos_engine::commands::tables::{do_sign_pre_bill, do_sign_table_order};
use pos_fiscal::payment::PaymentMethod;

// ── Setup ──────────────────────────────────────────────────────────

/// The PIN the seed gives this person (`seed_spf_test.sql`): changing one's
/// own PIN asks for the current one.
fn seeded_pin(insz: &str) -> Option<String> {
    let pin = match insz {
        "94060242576" => "1111",
        "84022899837" => "2222",
        "75061189702" => "4444",
        "80113078968" => "5555",
        _ => return None,
    };
    Some(pin.to_string())
}

/// A `TestApp` with the manual's catalogue and the fixture's operator.
async fn spf_app(operator_insz: &str) -> TestApp {
    let app = TestApp::new().await;
    {
        let conn = app.state.db.lock().unwrap();
        pos_engine::install::apply_seed(
            &conn,
            include_str!("../../../src-tauri/seed_spf_test.sql"),
        )
        .expect("seed");
    }
    // The fixture's operator is logged in, as a manager: the UCs cover
    // manager-only events (refund, copy, cash, reports).
    app.login_as(operator_insz, pos_core::user::UserRole::Admin);
    app
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "test helper: the flag names what the call switches"
)]
fn set_training_mode(app: &TestApp, on: bool) {
    app.state.config.lock().unwrap().training_mode = on;
}

/// The `data` object of a fixture's Variables file.
fn variables(uc: &str) -> Value {
    read_variables(&load_uc(&basic_set_root(), uc))["data"].clone()
}

fn operator(vars: &Value) -> String {
    vars["employeeId"].as_str().expect("employeeId").to_string()
}

/// Create an order and add the fixture's products through the UI's
/// command. Only positive quantities are ordered (refund lines are
/// produced by the refund command).
fn order_from(app: &TestApp, vars: &Value, order_type: OrderType, table: Option<i32>) -> i64 {
    let order = {
        let conn = app.state.db.lock().unwrap();
        pos_db::queries::orders::create_order(&conn, order_type, table, &operator(vars))
            .expect("create order")
    };
    for line in vars["transaction"]["transactionLines"].as_array().unwrap() {
        let product = &line["mainProduct"];
        let quantity = i32::try_from(pos_core::money::round_to_i64(
            product["quantity"].as_f64().unwrap(),
        ))
        .unwrap();
        if quantity <= 0 {
            continue;
        }
        let menu_item_id: i64 = product["productId"].as_str().unwrap().parse().unwrap();
        // Free-price products take the price the operator types in.
        let open_price: bool = app
            .state
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT open_price FROM menu_items WHERE id = ?1",
                [menu_item_id],
                |r| r.get(0),
            )
            .unwrap();
        let unit_price_cents = open_price
            .then(|| pos_core::money::cents_from_eur(product["unitPrice"].as_f64().unwrap()));
        do_add_order_line(
            &app.state,
            AddOrderLineInput {
                order_id: order.id,
                menu_item_id,
                quantity,
                modifiers_json: None,
                unit_price_cents,
            },
        )
        .expect("add order line");
    }
    order.id
}

/// Mount a fixture response, optionally overriding its `fdmRef` so a
/// later event of the same UC must reference exactly this ticket.
async fn mock_uc(app: &TestApp, uc: &str, fdm_ref: Option<&Value>) {
    let mut envelope = read_response_envelope(&load_uc(&basic_set_root(), uc));
    if let Some(fdm_ref) = fdm_ref {
        let data = envelope["data"].as_object_mut().unwrap();
        let (_, result) = data.iter_mut().next().expect("mutation result");
        result["fdmRef"] = fdm_ref.clone();
    }
    mock_response(app, envelope).await;
}

/// The archived requests built by pili-pos, oldest first. Also checks
/// that each event is archived under the label the FDM signed it with.
fn requests(app: &TestApp) -> Vec<Value> {
    for e in app.fiscal_events() {
        assert_eq!(
            Some(e.event_type.as_str()),
            e.event_label.as_deref(),
            "event {} archived as {} but signed by the FDM as {:?}",
            e.id,
            e.event_type,
            e.event_label
        );
    }
    app.fiscal_events()
        .iter()
        .filter_map(|e| e.event_data_json.as_deref())
        .map(|j| serde_json::from_str(j).unwrap())
        .collect()
}

/// The latest archived request.
fn requests_last(app: &TestApp) -> Value {
    requests(app).pop().expect("an archived request")
}

// ── Comparison ─────────────────────────────────────────────────────

/// An intended difference between pili-pos and the fixture.
struct Deviation {
    path: &'static str,
    reason: &'static str,
}

/// Format of the fields that identify the installation, not the sale.
fn check_identification(uc: &str, d: &Value) {
    let s = |k: &str| d[k].as_str().unwrap_or_else(|| panic!("{uc}: {k} missing"));
    let digits = |v: &str, n: usize| v.len() == n && v.bytes().all(|b| b.is_ascii_digit());
    assert!(
        ["FR", "NL", "DE", "EN"].contains(&s("language")),
        "{uc}: language"
    );
    let vat = s("vatNo");
    assert!(
        vat.starts_with("BE") && digits(&vat[2..], 10),
        "{uc}: vatNo {vat}"
    );
    assert!(digits(s("estNo"), 10), "{uc}: estNo");
    let pos_id = s("posId");
    assert!(
        pos_id.len() == 14 && pos_id.is_ascii(),
        "{uc}: posId {pos_id}"
    );
    assert!(
        d["posFiscalTicketNo"].as_i64().unwrap() >= 1,
        "{uc}: posFiscalTicketNo"
    );
    assert!(
        chrono::DateTime::parse_from_rfc3339(s("posDateTime")).is_ok(),
        "{uc}: posDateTime"
    );
    assert!(!s("posSwVersion").is_empty(), "{uc}: posSwVersion");
    let device = s("deviceId");
    let mac = device.split(':').collect::<Vec<_>>();
    assert!(
        mac.len() == 6
            && mac
                .iter()
                .all(|b| b.len() == 2 && b.chars().all(|c| c.is_ascii_hexdigit())),
        "{uc}: deviceId is the terminal's MAC address, got {device:?}"
    );
    assert!(!s("terminalId").is_empty(), "{uc}: terminalId");
    assert!(
        uuid::Uuid::parse_str(s("bookingPeriodId")).is_ok(),
        "{uc}: bookingPeriodId"
    );
    assert!(
        chrono::NaiveDate::parse_from_str(s("bookingDate"), "%Y-%m-%d").is_ok(),
        "{uc}: bookingDate"
    );
    assert!(digits(s("employeeId"), 11), "{uc}: employeeId");
    if let Some(lines) = d["transaction"]["transactionLines"].as_array() {
        for l in lines {
            assert!(
                !l["mainProduct"]["productName"]
                    .as_str()
                    .unwrap_or("")
                    .is_empty(),
                "{uc}: productName"
            );
            assert!(
                !l["mainProduct"]["departmentName"]
                    .as_str()
                    .unwrap_or("")
                    .is_empty(),
                "{uc}: departmentName"
            );
        }
    }
}

/// Compare one request with its fixture and record the evidence.
fn assert_matches_fixture(uc: &str, ours: &Value, fixture: &Value, allowed: &[Deviation]) {
    check_identification(uc, ours);
    check_own_names(uc, ours);
    let mut found = Vec::new();
    diff(
        "",
        &business_view(ours),
        &business_view(fixture),
        &mut found,
    );

    let unexpected: Vec<_> = found
        .iter()
        .filter(|(p, _, _)| !allowed.iter().any(|d| d.path == p))
        .collect();
    let stale: Vec<_> = allowed
        .iter()
        .filter(|d| !found.iter().any(|(p, _, _)| p == d.path))
        .map(|d| d.path)
        .collect();

    write_check_report(uc, &found, allowed);
    assert!(
        unexpected.is_empty(),
        "{uc}: request differs from the fixture: {unexpected:#?}"
    );
    assert!(
        stale.is_empty(),
        "{uc}: listed deviations no longer occur: {stale:?}"
    );
}

fn write_check_report(uc: &str, found: &[(String, Value, Value)], allowed: &[Deviation]) {
    let Ok(dir) = std::env::var("UC_EVIDENCE_DIR") else {
        return;
    };
    let deviations: Vec<Value> = found
        .iter()
        .map(|(path, ours, fixture)| {
            let reason = allowed.iter().find(|d| d.path == path).map(|d| d.reason);
            json!({ "path": path, "piliPos": ours, "fixture": fixture, "reason": reason })
        })
        .collect();
    let report = json!({
        "uc": uc,
        "checked": "business fields equal; identification fields by format; names present",
        "deviations": deviations,
    });
    let dir = std::path::Path::new(&dir);
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        dir.join(format!("{uc}_check.json")),
        serde_json::to_string_pretty(&report).unwrap(),
    )
    .unwrap();
}

// ── Sales (N) ──────────────────────────────────────────────────────

const TYPING_ERROR: Deviation = Deviation {
    path: "transaction.transactionLines[1].productName",
    reason: "a typing error of the fixture, 'Burger of teh CHEF'",
};

/// pili-pos sells dine-in orders through a table (Tables → order →
/// checkout), so a settled dine-in sale carries its table; the
/// fixture's "direct sale" has no cost center.
const TABLE_SALE: Deviation = Deviation {
    path: "costCenter.type",
    reason: "dine-in sales are settled from a table and carry costCenter TABLE",
};

/// Advanced Set UC4112: a Perrier and 0.278 kg of the catch of the day at
/// 45 EUR/kg, the weight coming from the scale simulator, paid in cash.
#[tokio::test]
// covers: FAQ_Q201
async fn uc4112_weighed_product() {
    let fixture = load_uc(&advanced_set_root(), "UC4112");
    let vars = read_variables(&fixture)["data"].clone();
    let app = spf_app(&operator(&vars)).await;
    // order_from skips what is not a whole quantity: the weighing is the scale's.
    let order_id = order_from(&app, &vars, OrderType::DineIn, Some(1));
    let scale = pos_scale_mock::MockScale::new("4711F336");
    let address = scale.spawn().await;
    app.state.config.lock().unwrap().scale = Some(pos_core::config::ScaleConfig {
        tcp_address: address.to_string(),
        price_digits: 5,
        check_values: Vec::new(),
        weigh_timeout_ms: 5000,
    });
    scale.load(278);
    let line = do_scale_start_weighing(
        &app.state,
        ScaleWeighInput {
            order_id,
            menu_item_id: 22005,
            modifier_ids: Vec::new(),
        },
    )
    .await
    .expect("weigh");
    assert_eq!(line.weighed_amount_cents, Some(1251));
    mock_response(&app, read_response_envelope(&fixture)).await;

    let result = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    assert_matches_fixture("UC4112", &requests(&app)[0], &vars, &[TABLE_SALE]);
    app.dump_evidence("UC4112");
}

#[tokio::test]
// covers: FAQ_Q505
async fn m110_sale() {
    let vars = variables("M110");
    let app = spf_app(&operator(&vars)).await;
    let order_id = order_from(&app, &vars, OrderType::DineIn, Some(1));
    mock_uc(&app, "M110", None).await;

    let result = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    assert_matches_fixture("M110", &requests(&app)[0], &vars, &[TABLE_SALE]);
    app.dump_evidence("M110");
}

#[tokio::test]
// covers: FAQ_Q301
async fn m111_full_refund() {
    let sale = variables("M110");
    let refund = variables("M111");
    let app = spf_app(&operator(&refund)).await;
    let order_id = order_from(&app, &sale, OrderType::DineIn, Some(1));
    // The sale's FDM response carries the reference the refund must cite.
    mock_uc(&app, "M110", Some(&refund["fdmRef"])).await;
    mock_uc(&app, "M111", None).await;

    do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    let original = app.fiscal_events()[0].id;
    let items = vec![
        RefundItem {
            line_id: None,
            menu_item_id: 10006,
            quantity: 2,
        },
        RefundItem {
            line_id: None,
            menu_item_id: 22001,
            quantity: 1,
        },
    ];
    let result = do_refund_checkout(&app.state, original, items, operator(&refund))
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    assert_matches_fixture("M111", &requests(&app)[1], &refund, &[]);
    app.dump_evidence("M111");
}

#[tokio::test]
async fn m112b_partial_refund_as_a_separate_ticket() {
    let sale = variables("M112B_signSale_RefundPartial/M112B_1");
    let refund = variables("M112B_signSale_RefundPartial/M112B_2");
    let app = spf_app(&operator(&refund)).await;
    let order_id = order_from(&app, &sale, OrderType::DineIn, Some(1));
    mock_uc(&app, "M112B_signSale_RefundPartial/M112B_1", None).await;
    mock_uc(&app, "M112B_signSale_RefundPartial/M112B_2", None).await;

    do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert_matches_fixture("M112B_1", &requests(&app)[0], &sale, &[TABLE_SALE]);

    let original = app.fiscal_events()[0].id;
    let result = do_refund_checkout(
        &app.state,
        original,
        vec![RefundItem {
            line_id: None,
            menu_item_id: 10006,
            quantity: 1,
        }],
        operator(&refund),
    )
    .await
    .unwrap();
    assert!(result.success, "{:?}", result.error);

    assert_matches_fixture(
        "M112B_2",
        &requests(&app)[1],
        &refund,
        &[Deviation {
            path: "fdmRef",
            reason: "pili-pos references the refunded ticket on every refund \
                     (FLUX_REMBOURSEMENT_FR.md); the fixture's partial refund \
                     carries no reference",
        }],
    );
    app.dump_evidence("M112B");
}

/// M112A asks for a refund and a new sale on ONE ticket. The till declares
/// M112B instead (`FLUX_REMBOURSEMENT_FR.md`): the same scenario comes out as
/// a refund and a sale, each its own ticket. Together they are the lines, the
/// total and the cash of the fixture, and no ticket mixes the two signs.
#[tokio::test]
async fn the_refund_and_the_new_sale_are_two_tickets_with_the_same_lines() {
    let sale = variables("M112A_signSale_RefundPartial/M112A_1");
    let mixed = variables("M112A_signSale_RefundPartial/M112A_2");
    let app = spf_app(&operator(&sale)).await;
    app.use_admission_mock().await;
    let order_id = order_from(&app, &sale, OrderType::DineIn, Some(1));
    let sold = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sold.success, "{:?}", sold.error);
    assert_matches_fixture("M112A_1", &requests(&app)[0], &sale, &[TABLE_SALE]);

    app.login_as(&operator(&mixed), pos_core::user::UserRole::Admin);
    let martini = RefundItem {
        line_id: None,
        menu_item_id: 10006,
        quantity: 1,
    };
    let back = do_refund_checkout(
        &app.state,
        sold.fiscal_event_id.unwrap(),
        vec![martini],
        operator(&mixed),
    )
    .await
    .unwrap();
    assert!(back.success, "{:?}", back.error);
    // `order_from` orders the positive lines only: the Coca and the dessert.
    let order_id = order_from(&app, &mixed, OrderType::DineIn, Some(1));
    let again = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(again.success, "{:?}", again.error);

    let all = requests(&app);
    let [first, refund, new_sale] = &all[..] else {
        panic!("three tickets: {}", all.len());
    };
    let number = |r: &Value| r["posFiscalTicketNo"].as_i64().unwrap();
    assert_eq!(number(refund), number(first) + 1);
    assert_eq!(number(new_sale), number(refund) + 1);
    // Only the refund names the ticket it takes back.
    assert!(refund["fdmRef"].is_object());
    assert_eq!(new_sale.get("fdmRef"), None);

    let lines = |r: &Value| {
        let view = business_view(r);
        view["transaction"]["transactionLines"]
            .as_array()
            .unwrap()
            .clone()
    };
    let negative = |r: &Value| -> Vec<bool> {
        lines(r)
            .iter()
            .map(|l| l["quantity"].as_f64().unwrap() < 0.0)
            .collect()
    };
    assert_eq!(negative(refund), [true]);
    assert_eq!(negative(new_sale), [false, false]);
    let ours: Vec<Value> = [lines(refund), lines(new_sale)].concat();
    let mut found = Vec::new();
    diff("", &json!(ours), &json!(lines(&mixed)), &mut found);
    // The accents of "crème brûlée" are folded before the FDM.
    found.retain(|(path, _, fixture)| {
        let name = fixture.as_str().unwrap_or_default();
        !(path == "[2].productName" && name == "crème brûlée")
    });
    assert!(found.is_empty(), "{found:#?}");

    let cents = |v: &Value| pos_core::money::cents_from_eur(v.as_f64().unwrap());
    let total = |r: &Value| cents(&r["transaction"]["transactionTotal"]);
    assert_eq!(total(refund) + total(new_sale), total(&mixed));
    let cash = |r: &Value| -> i64 {
        r["financials"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| cents(&f["amount"]))
            .sum()
    };
    assert_eq!((cash(refund), cash(new_sale)), (-1200, 1305));
    assert_eq!(cash(refund) + cash(new_sale), cash(&mixed));
}

/// `UC4103bis` splits a bottle of wine in halves. The till splits whole units
/// only: the same table gives the same two bills but for the bottle, which is
/// whole on one of them, and what is signed adds up to the order. (Two people
/// who share it pay one ticket with two payments: UC4119.)
#[cfg(feature = "hubrise")]
#[tokio::test]
async fn the_bottle_stays_whole_on_one_of_the_two_bills() {
    use pos_engine::commands::bill_split::{BillUnits, do_start_bill_split};
    use pos_engine::commands::order::do_list_order_lines;
    const BOTTLE: &str = "15001";
    let uc = |step: &str| {
        let uc = load_uc(&advanced_set_root(), &format!("UC4103bis_SplitBill/{step}"));
        read_variables(&uc)["data"].clone()
    };
    let (order, bill_1, bill_2) = (uc("UC4103bis_1"), uc("UC4103bis_2"), uc("UC4103bis_3"));
    let app = spf_app(&operator(&order)).await;
    app.use_admission_mock().await;
    let table = order_from(&app, &order, OrderType::DineIn, Some(1));
    do_sign_table_order(&app.state, table).await.unwrap();

    app.login_as(&operator(&bill_1), pos_core::user::UserRole::Admin);
    let units = do_list_order_lines(&app.state, table)
        .unwrap()
        .iter()
        .filter(|l| l.menu_item_id.to_string() != BOTTLE)
        .map(|l| BillUnits {
            line_id: l.id,
            quantity: 1,
        })
        .collect();
    let bill = do_start_bill_split(&app.state, table, units).await.unwrap();
    for (order_id, method) in [
        (bill.order.id, CheckoutPaymentMethod::Cash),
        (table, CheckoutPaymentMethod::Card),
    ] {
        let paid = do_checkout(&app.state, order_id, method).await.unwrap();
        assert!(paid.success, "{:?}", paid.error);
    }

    let all = requests(&app);
    let [signed_order, signed_1, signed_2] = &all[..] else {
        panic!("an order and two bills: {}", all.len());
    };
    assert_matches_fixture("UC4103bis_1", signed_order, &order, &[]);
    let bottles = |r: &Value| -> Vec<f64> {
        r["transaction"]["transactionLines"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["mainProduct"]["productId"] == BOTTLE)
            .map(|l| l["mainProduct"]["quantity"].as_f64().unwrap())
            .collect()
    };
    let without_bottle = |r: &Value| -> Value {
        let view = business_view(r);
        let lines = view["transaction"]["transactionLines"].as_array().unwrap();
        lines
            .iter()
            .filter(|l| l["productId"] != BOTTLE)
            .cloned()
            .collect()
    };
    for (ours, fixture) in [(signed_1, &bill_1), (signed_2, &bill_2)] {
        let mut found = Vec::new();
        diff(
            "",
            &without_bottle(ours),
            &without_bottle(fixture),
            &mut found,
        );
        assert!(found.is_empty(), "{found:#?}");
        assert_eq!(ours["costCenter"], signed_order["costCenter"]);
        assert_eq!(bottles(fixture), [0.5]);
    }
    assert_eq!((bottles(signed_1), bottles(signed_2)), (vec![], vec![1.0]));
    let total = |r: &Value| {
        pos_core::money::cents_from_eur(r["transaction"]["transactionTotal"].as_f64().unwrap())
    };
    assert_eq!((total(signed_1), total(signed_2)), (7152, 9500));
    assert_eq!(total(&bill_1) + total(&bill_2), 16652);
    assert_eq!(total(signed_order), 16652);
}

/// UC280: a menu with its dishes and wines. The till signs it as one product
/// at one VAT rate. That is right for a menu of food; one with wines in it,
/// like this one, needs its share at 21 % (`subProducts`), which the till
/// does not offer: the dossier declares it so, and the seed keeps the product
/// off the menu.
#[tokio::test]
async fn a_menu_is_one_product_at_one_rate() {
    let uc = load_uc(&advanced_set_root(), "UC280_CompositeProduct");
    let vars = read_variables(&uc)["data"].clone();
    let app = spf_app(&operator(&vars)).await;
    app.use_admission_mock().await;
    let on_the_menu = |app: &TestApp| -> bool {
        app.state
            .db
            .lock()
            .unwrap()
            .query_row("SELECT active FROM menu_items WHERE id = 30010", [], |r| {
                r.get(0)
            })
            .unwrap()
    };
    assert!(!on_the_menu(&app), "not offered as it is");
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "UPDATE menu_items SET active = 1 WHERE id = 30010;
             UPDATE categories SET active = 1 WHERE id = 30;",
        )
        .unwrap();
    let order_id = order_from(&app, &vars, OrderType::DineIn, Some(1));
    let sold = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sold.success, "{:?}", sold.error);

    let signed = requests_last(&app);
    let line = &signed["transaction"]["transactionLines"][0];
    assert_eq!(line["mainProduct"]["vats"].as_array().unwrap().len(), 1);
    assert_eq!(line.get("subProducts"), None);
    assert_matches_fixture(
        "UC280",
        &signed,
        &vars,
        &[
            TABLE_SALE,
            Deviation {
                path: "transaction.transactionLines[0].lineType",
                reason: "composite products are not supported: the menu is a single product",
            },
            Deviation {
                path: "transaction.transactionLines[0].vats",
                reason: "a single product carries its own VAT line (B 58,00)",
            },
        ],
    );
}

// ── Orders and pre-bills (P) ───────────────────────────────────────

#[tokio::test]
async fn m121_table_order() {
    let vars = variables("M121");
    let app = spf_app(&operator(&vars)).await;
    let order_id = order_from(&app, &vars, OrderType::DineIn, Some(1));
    mock_uc(&app, "M121", None).await;

    do_sign_table_order(&app.state, order_id).await.unwrap();

    assert_matches_fixture(
        "M121",
        &requests(&app)[0],
        &vars,
        &[Deviation {
            path: "ticketMedium",
            reason: "orders are not printed in v1.0.0 (no kitchen ticket), so the medium is NONE",
        }],
    );
    app.dump_evidence("M121");
}

#[tokio::test]
async fn m123_pre_bill() {
    let vars = variables("M123");
    let app = spf_app(&operator(&vars)).await;
    let order_id = order_from(&app, &vars, OrderType::DineIn, Some(1));
    // Unregistered lines are sent as an order before the pre-bill.
    mock_uc(&app, "M121", None).await;
    mock_uc(&app, "M123", None).await;

    do_sign_pre_bill(&app.state, order_id).await.unwrap();

    let requests = requests(&app);
    assert_eq!(requests.len(), 2, "order, then pre-bill");
    assert_matches_fixture("M123", &requests[1], &vars, &[]);
    app.dump_evidence("M123");
}

// covers: FAQ_Q212
#[tokio::test]
async fn m122_cost_center_change() {
    let vars = variables("M122");
    let app = spf_app(&operator(&vars)).await;
    // The order of M122 is its `to` side: the lines that end on T5.
    let order_lines = json!({
        "employeeId": vars["employeeId"],
        "transaction": vars["transfer"]["to"][0]["transaction"],
    });
    let order_id = order_from(&app, &order_lines, OrderType::DineIn, Some(1));
    // Unregistered lines are sent as an order before the move.
    mock_uc(&app, "M121", None).await;
    mock_uc(&app, "M122", None).await;

    let moved = do_transfer_table(&app.state, order_id, 5).await.unwrap();
    assert_eq!((moved.from_table, moved.to_table), (1, 5));

    let requests = requests(&app);
    assert_eq!(requests.len(), 2, "order, then cost center change");
    assert!(
        requests[0].get("transaction").is_some(),
        "the P ORDER first"
    );
    let transfer = &requests[1];
    assert_matches_fixture("M122", transfer, &vars, &[]);

    // One reference for the whole order on both sides, two table ids.
    let (from, to) = (
        &transfer["transfer"]["from"][0]["costCenter"],
        &transfer["transfer"]["to"][0]["costCenter"],
    );
    assert_eq!(from["reference"], to["reference"]);
    assert_eq!(from["reference"], format!("O{order_id}"));
    assert_ne!(from["id"], to["id"]);
    assert_eq!(
        (from["id"].as_str(), to["id"].as_str()),
        (Some("T01"), Some("T05"))
    );

    // The sale that follows is on T05, same reference.
    mock_uc(&app, "M110", None).await;
    let sale = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    let sale = requests_last(&app);
    assert_eq!(sale["costCenter"]["id"], "T05");
    assert_eq!(sale["costCenter"]["reference"], format!("O{order_id}"));
    app.dump_evidence("M122");
}

// ── Financial (F) ──────────────────────────────────────────────────

/// M132: the payment method of a cash sale corrected to a card. The
/// corrected sale is M110 (52 EUR in cash); the correction cites its
/// reference.
#[tokio::test]
async fn m132_payment_correction() {
    use pos_engine::commands::auth::do_set_pin;
    const PIN: &str = "4321";
    let sale = variables("M110");
    let vars = variables("M132");
    let app = spf_app(&operator(&vars)).await;
    do_set_pin(
        &app.state,
        operator(&vars),
        PIN.into(),
        seeded_pin(&operator(&vars)),
    )
    .unwrap();
    let order_id = order_from(&app, &sale, OrderType::DineIn, Some(1));
    // The sale's FDM response carries the reference the correction cites.
    mock_uc(&app, "M110", Some(&vars["fdmRef"])).await;
    mock_uc(&app, "M132", None).await;

    let sold = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sold.success, "{:?}", sold.error);
    let original = app.fiscal_events()[0].id;

    let done = do_correct_payment(
        &app.state,
        original,
        0,
        PaymentMethod::Card,
        operator(&vars),
        Some(PIN.into()),
    )
    .await
    .unwrap();
    assert!(done.success, "{:?}", done.error);

    let correction = &requests(&app)[1];
    assert_matches_fixture(
        "M132",
        correction,
        &vars,
        &[Deviation {
            path: "financials[0].type",
            reason: "without a linked terminal the operator cannot tell debit from credit: a card typed by hand is CARD_DEBIT, MANUAL (REPONSES_MANUEL_CERT §III.F); the comparator checks only type, amount and amountType, so the MANUAL input method (fixture AUTOMATIC) is not compared",
        }],
    );
    assert_eq!(correction["fdmRef"], vars["fdmRef"]);
    assert_eq!(correction["ticketMedium"], "NONE");
    app.dump_evidence("M132");
}

#[tokio::test]
// covers: FAQ_Q401
async fn m130_money_in() {
    let vars = variables("M130");
    let app = spf_app(&operator(&vars)).await;
    mock_uc(&app, "M130", None).await;

    let amount = vars["financials"][0]["amount"].as_f64().unwrap();
    do_money_in_out(
        &app.state,
        operator(&vars),
        pos_core::money::cents_from_eur(amount),
        MoneyDirection::In,
        "Fond de caisse".to_string(),
        DrawerAfter::Leave,
    )
    .await
    .unwrap();

    assert_matches_fixture("M130", &requests(&app)[0], &vars, &[]);
    app.dump_evidence("M130");
}

/// M133: the cash counted in the drawer, declared as it is.
#[tokio::test]
async fn m133_drawer_declaration() {
    let vars = variables("M133");
    let app = spf_app(&operator(&vars)).await;
    mock_uc(&app, "M133", None).await;

    let amount = vars["financials"][0]["amount"].as_f64().unwrap();
    do_money_in_out(
        &app.state,
        operator(&vars),
        pos_core::money::cents_from_eur(amount),
        MoneyDirection::Declaration,
        "Declaration tiroir".to_string(),
        DrawerAfter::Leave,
    )
    .await
    .unwrap();

    assert_matches_fixture("M133", &requests(&app)[0], &vars, &[]);
    app.dump_evidence("M133");
}

#[tokio::test]
async fn m131_drawer_open() {
    let vars = variables("M131");
    let app = spf_app(&operator(&vars)).await;
    mock_uc(&app, "M131", None).await;

    do_open_drawer_fiscal(&app.state, operator(&vars))
        .await
        .unwrap();

    assert_matches_fixture("M131", &requests(&app)[0], &vars, &[]);
    app.dump_evidence("M131");
}

// ── Social (S) ─────────────────────────────────────────────────────

#[tokio::test]
async fn m140_work_in() {
    let vars = variables("M140");
    let app = spf_app(&operator(&vars)).await;
    mock_uc(&app, "M140", None).await;

    do_work_in(&app.state, operator(&vars)).await.unwrap();

    assert_matches_fixture("M140", &requests(&app)[0], &vars, &[]);
    app.dump_evidence("M140");
}

#[tokio::test]
async fn m141_work_out() {
    let vars = variables("M141");
    let app = spf_app(&operator(&vars)).await;
    mock_uc(&app, "M141", None).await;

    do_work_out(&app.state, operator(&vars)).await.unwrap();

    assert_matches_fixture("M141", &requests(&app)[0], &vars, &[]);
    app.dump_evidence("M141");
}

// ── Invoice (I) ────────────────────────────────────────────────────

/// A saved customer named like the fixture's cost center reference.
fn fixture_customer(app: &TestApp, vars: &Value) -> i64 {
    do_save_b2b_customer(
        &app.state,
        B2bCustomerInput {
            id: None,
            vat_number: vars["customerVatNo"].as_str().unwrap().to_string(),
            name: vars["costCenter"]["reference"]
                .as_str()
                .unwrap()
                .to_string(),
            street: "Rue du Test 1".to_string(),
            postal_code: "4000".to_string(),
            city: "Liege".to_string(),
            country_code: "BE".to_string(),
        },
    )
    .expect("save customer")
    .id
}

#[tokio::test]
// covers: FAQ_Q505
async fn m150_invoice() {
    let sale = variables("M110");
    let invoice = variables("M150");
    let app = spf_app(&operator(&invoice)).await;
    // A Belgian customer is invoiced through Peppol (V11-D55).
    app.enable_peppol_section();
    let customer_id = fixture_customer(&app, &invoice);
    // Two sales, as the fixture's invoice references two events.
    let mut sale_ids = Vec::new();
    for _ in 0..2 {
        let order_id = order_from(&app, &sale, OrderType::DineIn, Some(1));
        mock_uc(&app, "M110", None).await;
        let result = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
            .await
            .unwrap();
        assert!(result.success, "{:?}", result.error);
        sale_ids.push(app.fiscal_events().last().unwrap().id);
    }
    mock_uc(&app, "M150", None).await;

    let invoiced = sale_ids.clone();
    let result = do_sign_invoice_fiscal(&app.state, sale_ids, customer_id, operator(&invoice))
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    let ours = &requests(&app)[2];
    assert_matches_fixture("M150", ours, &invoice, &[]);
    // The business fields the comparison does not cover: the invoice number is a year and a
    // sequence, the cost center names the customer.
    let no = ours["invoiceNo"].as_str().unwrap();
    assert_eq!(no.len(), 8, "{no}");
    assert!(no.chars().all(|c| c.is_ascii_digit()), "{no}");
    assert!(no.ends_with("0001"), "{no}");
    assert_eq!(ours["costCenter"]["type"], invoice["costCenter"]["type"]);
    assert_eq!(
        ours["costCenter"]["reference"],
        invoice["costCenter"]["reference"]
    );
    assert_eq!(ours["costCenter"]["id"], format!("C{customer_id}"));
    assert_eq!(ours["fdmRefs"].as_array().unwrap().len(), 2);
    app.assert_fdm_refs_of(ours, &invoiced);
    app.dump_evidence("M150");
}

// ── Copies (C) ─────────────────────────────────────────────────────

#[tokio::test]
async fn m160_copy_of_a_sale() {
    let sale = variables("M110");
    let copy = variables("M160");
    let app = spf_app(&operator(&copy)).await;
    let order_id = order_from(&app, &sale, OrderType::DineIn, Some(1));
    mock_uc(&app, "M110", Some(&copy["fdmRef"])).await;
    mock_uc(&app, "M160", None).await;

    do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    let original = app.fiscal_events()[0].id;
    let result = do_copy_ticket(&app.state, original, operator(&copy))
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    assert_matches_fixture("M160", &requests(&app)[1], &copy, &[]);
    app.dump_evidence("M160");
}

#[tokio::test]
async fn m161_copy_of_an_order() {
    let order = variables("M121");
    let copy = variables("M161");
    let app = spf_app(&operator(&copy)).await;
    let order_id = order_from(&app, &order, OrderType::DineIn, Some(1));
    mock_uc(&app, "M121", Some(&copy["fdmRef"])).await;
    mock_uc(&app, "M161", None).await;

    do_sign_table_order(&app.state, order_id).await.unwrap();
    let original = app.fiscal_events()[0].id;
    let result = do_copy_ticket(&app.state, original, operator(&copy))
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    assert_matches_fixture("M161", &requests(&app)[1], &copy, &[]);
    app.dump_evidence("M161");
}

// ── Training (T) ───────────────────────────────────────────────────

#[tokio::test]
async fn m170_work_in_in_training() {
    let vars = variables("M170");
    let app = spf_app(&operator(&vars)).await;
    set_training_mode(&app, true);
    mock_uc(&app, "M170", None).await;

    do_work_in(&app.state, operator(&vars)).await.unwrap();

    assert_matches_fixture("M170", &requests(&app)[0], &vars, &[]);
    app.dump_evidence("M170");
}

#[tokio::test]
async fn m171_sale_in_training() {
    let vars = variables("M171_signSale_Training");
    let app = spf_app(&operator(&vars)).await;
    set_training_mode(&app, true);
    let order_id = order_from(&app, &vars, OrderType::DineIn, Some(1));
    mock_uc(&app, "M171_signSale_Training", None).await;

    let result = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    assert_matches_fixture("M171", &requests(&app)[0], &vars, &[TABLE_SALE]);
    app.dump_evidence("M171");
}

/// M171B is M171 with the query style of the changelog 1.7: the
/// fields that are always null in training are `@skip`ped, so the
/// FDM's answer has no `shortSignature`, `verificationUrl` or
/// `vatCalc` at all. The sale is signed and archived all the same.
#[tokio::test]
async fn m171b_sale_in_training_with_skipped_fields() {
    let vars = variables("M171B_signSale_Training");
    let app = spf_app(&operator(&vars)).await;
    set_training_mode(&app, true);
    let order_id = order_from(&app, &vars, OrderType::DineIn, Some(1));
    let envelope = read_response_envelope(&load_uc(&basic_set_root(), "M171B_signSale_Training"));
    let result_obj = envelope["data"]["signSale"].as_object().unwrap();
    for skipped in ["shortSignature", "verificationUrl", "vatCalc"] {
        assert!(
            !result_obj.contains_key(skipped),
            "M171B answers without {skipped}"
        );
    }
    mock_response(&app, envelope).await;

    let result = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);
    let event = &app.fiscal_events()[0];
    assert_eq!(event.event_type, "T");
    assert!(event.short_signature.is_none());

    assert_matches_fixture("M171B", &requests(&app)[0], &vars, &[TABLE_SALE]);
    app.dump_evidence("M171B");
}

/// M172 copies a normal ticket (N 35/73) while the POS is in training
/// mode: the sale is made first, then training mode is switched on.
#[tokio::test]
async fn m172_copy_in_training() {
    let sale = variables("M110");
    let copy = variables("M172");
    let app = spf_app(&operator(&copy)).await;
    let order_id = order_from(&app, &sale, OrderType::DineIn, Some(1));
    mock_uc(&app, "M110", Some(&copy["fdmRef"])).await;
    mock_uc(&app, "M172", None).await;

    do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    set_training_mode(&app, true);
    let original = app.fiscal_events()[0].id;
    let result = do_copy_ticket(&app.state, original, operator(&copy))
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);
    assert_eq!(app.fiscal_events()[1].event_type, "T");

    assert_matches_fixture(
        "M172",
        &requests(&app)[1],
        &copy,
        &[Deviation {
            path: "ticketMedium",
            reason: "copies are printed in training mode too, so the medium is PAPER",
        }],
    );
    app.dump_evidence("M172");
}

// ── Advanced Set cases pili-pos supports ──────────────────────────

/// UC230: 3 Dry Martini ordered, corrected at once to 2, paid by debit
/// card. The operator lowers the quantity on the order screen; the
/// journal keeps the 3 and the -1, and the sale carries both, the -1
/// with negQuantityReason CORRECTION.
#[tokio::test]
// covers: FAQ_Q301
async fn uc230_a_line_corrected_before_payment() {
    let fixture = load_uc(&advanced_set_root(), "UC230");
    let vars = read_variables(&fixture)["data"].clone();
    let app = spf_app(&operator(&vars)).await;
    let order_id = order_from(&app, &vars, OrderType::DineIn, Some(1));
    let line = &pos_engine::commands::order::do_list_order_lines(&app.state, order_id).unwrap()[0];
    assert_eq!(line.quantity, 3);
    pos_engine::commands::order::do_update_order_line_quantity(&app.state, line.id, 2).unwrap();
    mock_from_fixture(&app, &fixture).await;

    let result = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    let ours = &requests(&app)[0];
    assert_eq!(
        ours["transaction"]["transactionLines"][1]["mainProduct"]["negQuantityReason"],
        "CORRECTION"
    );
    assert_matches_fixture("UC230", ours, &vars, &[TABLE_SALE]);
    app.dump_evidence("UC230");
}

/// UC4119: table T1 ordered by John, then paid by Elisa a third each
/// in cash, by card and in meal vouchers, on one VAT ticket. Only the
/// cash third is rounded (+0,01).
#[tokio::test]
async fn uc4119_split_payment_on_one_ticket() {
    use pos_engine::commands::checkout::{PaymentPart, do_checkout_split};
    let order_uc = load_uc(&advanced_set_root(), "UC4119_SplitPayment/UC4119_1");
    let sale_uc = load_uc(&advanced_set_root(), "UC4119_SplitPayment/UC4119_2");
    let order_vars = read_variables(&order_uc)["data"].clone();
    let sale_vars = read_variables(&sale_uc)["data"].clone();
    let app = spf_app(&operator(&order_vars)).await;
    let order_id = order_from(&app, &order_vars, OrderType::DineIn, Some(1));
    mock_from_fixture(&app, &order_uc).await;
    do_sign_table_order(&app.state, order_id).await.unwrap();

    app.login_as(&operator(&sale_vars), pos_core::user::UserRole::Admin);
    mock_from_fixture(&app, &sale_uc).await;
    let result = do_checkout_split(
        &app.state,
        order_id,
        &[
            PaymentPart::cash(),
            PaymentPart::of(CheckoutPaymentMethod::Card, 3104),
            PaymentPart::of(CheckoutPaymentMethod::MealVoucher, 3104),
        ],
        None,
    )
    .await
    .unwrap();
    assert!(result.success, "{:?}", result.error);

    let r = requests(&app);
    assert_matches_fixture("UC4119_1", &r[0], &order_vars, &[TYPING_ERROR]);
    assert_matches_fixture(
        "UC4119_2",
        &r[1],
        &sale_vars,
        &[
            TYPING_ERROR,
            Deviation {
                path: "financials[0].type",
                reason: "the operator does not tell debit from credit cards: CARD_DEBIT",
            },
        ],
    );
    app.dump_evidence("UC4119");
}

/// UC4109: a business menu all-in ordered on table 1, then the
/// customer leaves without paying. A manager closes the table unpaid:
/// the sale is signed with no payment line.
// covers: UC4109
#[tokio::test]
async fn uc4109_unpaid_table() {
    use pos_engine::commands::auth::do_set_pin;
    use pos_engine::commands::unpaid::do_close_unpaid;
    let order_uc = load_uc(&advanced_set_root(), "UC4109_NoPayment/UC4109_1");
    let sale_uc = load_uc(&advanced_set_root(), "UC4109_NoPayment/UC4109_2");
    let order_vars = read_variables(&order_uc)["data"].clone();
    let sale_vars = read_variables(&sale_uc)["data"].clone();
    let app = spf_app(&operator(&order_vars)).await;
    // The menu is sold here as one product (the seed keeps it off the
    // menu: composite products are not offered).
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "UPDATE menu_items SET active = 1 WHERE id = 30010;
             UPDATE categories SET active = 1 WHERE id = 30;",
        )
        .unwrap();
    let order_id = order_from(&app, &order_vars, OrderType::DineIn, Some(1));
    mock_from_fixture(&app, &order_uc).await;
    do_sign_table_order(&app.state, order_id).await.unwrap();

    let manager = operator(&sale_vars);
    app.login_as(&manager, pos_core::user::UserRole::Admin);
    do_set_pin(
        &app.state,
        manager.clone(),
        "4321".into(),
        seeded_pin(&manager),
    )
    .unwrap();
    mock_from_fixture(&app, &sale_uc).await;
    let result = do_close_unpaid(&app.state, order_id, &manager, Some("4321"))
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    // The menu is one product here, not a composite of its dishes:
    // its VAT is on the line itself. `financials: []` matches exactly.
    let menu = [
        Deviation {
            path: "transaction.transactionLines[0].lineType",
            reason: "composite products are not supported: the menu is a single product",
        },
        Deviation {
            path: "transaction.transactionLines[0].vats",
            reason: "a single product carries its own VAT line (B 58,00)",
        },
    ];
    let r = requests(&app);
    assert_matches_fixture("UC4109_1", &r[0], &order_vars, &menu);
    assert_matches_fixture("UC4109_2", &r[1], &sale_vars, &menu);
    app.dump_evidence("UC4109");
}

// ── Discounts taken at the till (Advanced Set 1.6) ───────────────────

const MANAGER_PIN: &str = "4321";

/// An order discount as a manager gives it at the till.
fn order_discount(
    kind: pos_engine::commands::discount::DiscountKind,
    value: Option<i64>,
) -> pos_engine::commands::discount::DiscountInput {
    use pos_engine::commands::discount::{DiscountInput, DiscountReason, DiscountTarget};
    DiscountInput {
        target: DiscountTarget::Order,
        kind,
        value,
        reason_code: DiscountReason::CommercialGesture,
        reason_text: None,
    }
}

/// UC223 through the till: a 50 % ticket discount on 2 Carpaccio and
/// 1 Dry Martini, paid by card. The manager gives it on the order
/// before payment; the sale carries it as a priceChange of scope EVENT
/// on each line (26 = 20 + 6), `lineTotal` and `transactionTotal` after
/// it.
// covers: UC223
#[tokio::test]
async fn uc223_event_discount_at_the_till() {
    use pos_engine::commands::auth::do_set_pin;
    use pos_engine::commands::discount::{DiscountKind, do_apply_discount};
    let fixture = load_uc(&advanced_set_root(), "UC223");
    let vars = read_variables(&fixture)["data"].clone();
    let app = spf_app(&operator(&vars)).await;
    do_set_pin(
        &app.state,
        operator(&vars),
        MANAGER_PIN.into(),
        seeded_pin(&operator(&vars)),
    )
    .unwrap();
    let order_id = order_from(&app, &vars, OrderType::DineIn, Some(1));
    let done = do_apply_discount(
        &app.state,
        order_id,
        order_discount(DiscountKind::Percent, Some(50)),
        operator(&vars),
        Some(MANAGER_PIN.into()),
    )
    .await
    .unwrap();
    assert_eq!(done.order.total_cents, 2600);
    assert!(done.registration_error.is_none());
    mock_from_fixture(&app, &fixture).await;

    let result = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    let ours = &requests(&app)[0];
    let changes = |i: usize| {
        &ours["transaction"]["transactionLines"][i]["mainProduct"]["vats"][0]["priceChanges"][0]
    };
    assert_eq!(changes(0)["amount"], -20.0);
    assert_eq!(changes(1)["amount"], -6.0);
    assert_eq!(changes(0)["groupingId"], 1);
    assert_eq!(changes(0)["type"], "PUBLIC");
    assert_ne!(changes(0)["name"].as_str().unwrap().len(), 0);
    assert_matches_fixture("UC223", ours, &vars, &[TABLE_SALE]);
    app.dump_evidence("UC223");
}

/// UC225A step 2 and UC225B step 2 through the till: 2 Carpaccio
/// registered by a P, then a 20 % discount. The table was already
/// registered, so the discount signs a P right away: -2 with
/// negQuantityReason `PRICE_CHANGE`, then +2 with the change (UC225A
/// `2_ORDER`). The cash sale then carries the journal: +2, -2
/// `PRICE_CHANGE`, +2 with the change (UC225B `2_SALE`, "version B").
// covers: UC225A, UC225B
#[tokio::test]
async fn uc225a_discount_after_registration() {
    use pos_engine::commands::auth::do_set_pin;
    use pos_engine::commands::discount::{DiscountKind, do_apply_discount};
    let first = load_uc(
        &advanced_set_root(),
        "UC225A_PriceChange_IndirectSale/1_ORDER",
    );
    let second = load_uc(
        &advanced_set_root(),
        "UC225A_PriceChange_IndirectSale/2_ORDER",
    );
    let sale = load_uc(
        &advanced_set_root(),
        "UC225B_PriceChange_IndirectSale/2_SALE",
    );
    let first_vars = read_variables(&first)["data"].clone();
    let second_vars = read_variables(&second)["data"].clone();
    let sale_vars = read_variables(&sale)["data"].clone();
    let app = spf_app(&operator(&first_vars)).await;
    do_set_pin(
        &app.state,
        operator(&first_vars),
        MANAGER_PIN.into(),
        seeded_pin(&operator(&first_vars)),
    )
    .unwrap();
    let order_id = order_from(&app, &first_vars, OrderType::DineIn, Some(1));
    mock_from_fixture(&app, &first).await;
    mock_from_fixture(&app, &second).await;
    mock_from_fixture(&app, &sale).await;

    do_sign_table_order(&app.state, order_id).await.unwrap();
    let done = do_apply_discount(
        &app.state,
        order_id,
        order_discount(DiscountKind::Percent, Some(20)),
        operator(&first_vars),
        Some(MANAGER_PIN.into()),
    )
    .await
    .unwrap();
    assert!(done.registration_error.is_none(), "{done:?}");
    assert_eq!(done.order.total_cents, 3200);

    let result = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    let r = requests(&app);
    assert_eq!(r.len(), 3, "order, immediate order, sale");
    assert_matches_fixture("UC225A_1", &r[0], &first_vars, &[]);
    let scope = |path: &'static str| Deviation {
        path,
        reason: "an order discount is an EVENT scope change, the fixture's one-line order uses LINE",
    };
    assert_matches_fixture(
        "UC225A_2",
        &r[1],
        &second_vars,
        &[scope(
            "transaction.transactionLines[1].vats[0].priceChanges[0].scope",
        )],
    );
    assert_matches_fixture(
        "UC225B_2",
        &r[2],
        &sale_vars,
        &[scope(
            "transaction.transactionLines[2].vats[0].priceChanges[0].scope",
        )],
    );
    app.dump_evidence("UC225A");
}

/// UC229B through the till: 2 Burger and 1 Coca Cola, the Coca Cola
/// offered. A priceChange of scope LINE takes the whole line (-3,04),
/// its `lineTotal` is 0 and the sale comes to 56,00 EUR in cash.
// covers: UC229B
#[tokio::test]
async fn uc229b_free_line_at_the_till() {
    use pos_engine::commands::auth::do_set_pin;
    use pos_engine::commands::discount::{
        DiscountInput, DiscountKind, DiscountReason, DiscountTarget, do_apply_discount,
    };
    let fixture = load_uc(&advanced_set_root(), "UC229B");
    let vars = read_variables(&fixture)["data"].clone();
    let app = spf_app(&operator(&vars)).await;
    do_set_pin(
        &app.state,
        operator(&vars),
        MANAGER_PIN.into(),
        seeded_pin(&operator(&vars)),
    )
    .unwrap();
    let order_id = order_from(&app, &vars, OrderType::DineIn, Some(1));
    let coca = pos_engine::commands::order::do_list_order_lines(&app.state, order_id)
        .unwrap()
        .into_iter()
        .find(|l| l.menu_item_id == 12009)
        .expect("the Coca Cola line");
    let done = do_apply_discount(
        &app.state,
        order_id,
        DiscountInput {
            target: DiscountTarget::Line { line_id: coca.id },
            kind: DiscountKind::Free,
            value: None,
            reason_code: DiscountReason::CommercialGesture,
            reason_text: None,
        },
        operator(&vars),
        Some(MANAGER_PIN.into()),
    )
    .await
    .unwrap();
    assert_eq!(done.order.total_cents, 5600);
    mock_from_fixture(&app, &fixture).await;

    let result = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    let ours = &requests(&app)[0];
    let free = &ours["transaction"]["transactionLines"][1];
    assert_eq!(free["lineTotal"], 0.0);
    assert_eq!(
        free["mainProduct"]["vats"][0]["priceChanges"][0]["scope"],
        "LINE"
    );
    assert_matches_fixture(
        "UC229B",
        ours,
        &vars,
        &[
            TABLE_SALE,
            Deviation {
                path: "transaction.transactionLines[1].vats[0].label",
                reason: "the catalogue has the Coca Cola at VAT A (the scenario says A); the fixture's request labels it B",
            },
        ],
    );
    app.dump_evidence("UC229B");
}

// ── Catalogue guards ───────────────────────────────────────────────

fn add(app: &TestApp, order_id: i64, menu_item_id: i64, price: Option<i64>) -> Result<(), String> {
    do_add_order_line(
        &app.state,
        AddOrderLineInput {
            order_id,
            menu_item_id,
            quantity: 1,
            modifiers_json: None,
            unit_price_cents: price,
        },
    )
    .map(|_| ())
}

#[tokio::test]
async fn catalogue_prices_cannot_be_overridden() {
    let app = spf_app("84022899837").await;
    let order_id = {
        let conn = app.state.db.lock().unwrap();
        pos_db::queries::orders::create_order(&conn, OrderType::DineIn, Some(1), "84022899837")
            .unwrap()
            .id
    };
    // Dry Martini has a fixed price; the Dish of the day is free-price.
    assert!(add(&app, order_id, 10006, Some(100)).is_err());
    assert!(add(&app, order_id, 22010, None).is_err());
    assert!(add(&app, order_id, 22010, Some(0)).is_err());
    assert!(add(&app, order_id, 22010, Some(2000)).is_ok());
    // A product sold by weight only ever gets its line from the scale.
    assert_eq!(
        add(&app, order_id, 22005, None).unwrap_err(),
        pos_engine::commands::errors::LINE_NEEDS_SCALE
    );
}

#[tokio::test]
async fn takeaway_orders_use_the_takeaway_vat_label() {
    let app = spf_app("84022899837").await;
    let order_id = {
        let conn = app.state.db.lock().unwrap();
        pos_db::queries::orders::create_order(&conn, OrderType::Takeaway, None, "84022899837")
            .unwrap()
            .id
    };
    add(&app, order_id, 22001, None).unwrap(); // Burger: B on site, C takeaway
    add(&app, order_id, 10006, None).unwrap(); // Dry Martini: A both
    let lines = {
        let conn = app.state.db.lock().unwrap();
        pos_db::queries::orders::get_order_lines(&conn, order_id).unwrap()
    };
    let vat: Vec<_> = lines.iter().map(|l| l.vat_code.as_str()).collect();
    assert_eq!(vat, ["C", "A"]);
    assert_eq!(lines[0].department_id, "22");
}
