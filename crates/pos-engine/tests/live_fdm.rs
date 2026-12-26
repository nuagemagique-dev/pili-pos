//! An operator day signed by a live FDM (the module2 cloud simulator).
//!
//! Ignored by default and never run in CI. Run it by hand, one test at
//! a time:
//!
//! ```bash
//! scripts/live_fdm.sh            # loads .env.live, see the script
//! ```
//!
//! | Variable | Default | Purpose |
//! |---|---|---|
//! | `PILI_LIVE_FDM_URL`      | -                | FDM GraphQL endpoint (required, else every test returns) |
//! | `PILI_LIVE_FDM_TOKEN`    | unset            | bearer token, handed to the app through `fdm_token_file` |
//! | `PILI_LIVE_POS_ID`       | `CPOS0031234567` | posId the FDM allows |
//! | `PILI_LIVE_SIMULATOR_VERSION` | unset       | `Simulator-Version` header (module2 simulator; unset = latest) |
//! | `PILI_LIVE_PAUSE_MS`     | `1000`           | least gap between two calls |
//! | `PILI_LIVE_MAX_REQUESTS` | `60`             | calls per run, past it nothing is forwarded |
//! | `UC_EVIDENCE_DIR`         | unset            | where each signed request and response is written |
//! | `PILI_LIVE_RECORD_DIR`   | unset            | where each call is recorded as it went over the wire |
//!
//! Only what holds on any FDM is asserted: every command succeeds (so
//! each response passed the POS's own response check), counters grow
//! per label and in total, N events alone carry a short signature and a
//! verification URL, and a refund or a copy cites the event it refers
//! to. No counter or amount from the official fixtures.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]
#![expect(
    clippy::print_stderr,
    reason = "a live run reports a skipped run on stderr"
)]

use pos_engine_testkit as common;
use pos_fiscal::types::Mode;

use std::collections::HashMap;

use common::*;
use serde_json::Value;

use pos_core::order::OrderType;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_check_fdm_status, do_checkout};
use pos_engine::commands::copy::do_copy_ticket;
use pos_engine::commands::financial::{
    DrawerAfter, MoneyDirection, do_money_in_out, do_open_drawer_fiscal,
};
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};
use pos_engine::commands::refund::{RefundItem, do_refund_checkout};
use pos_engine::commands::report::{
    do_generate_user_x_report, do_generate_x_report, do_generate_z_report,
};
use pos_engine::commands::social::{do_work_in, do_work_out};
use pos_engine::commands::tables::{do_sign_pre_bill, do_sign_table_order};

/// The test setup's operator (`UC_TestSetup_20240806`).
const INSZ: &str = "75061189702";

async fn live_app() -> Option<TestApp> {
    let Some(url) = live_url() else {
        eprintln!("PILI_LIVE_FDM_URL not set: skipping (see scripts/live_fdm.sh)");
        return None;
    };
    let app = TestApp::live(url).await;
    {
        let conn = app.state.db.lock().unwrap();
        conn.execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1), (2, 1, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, sort_order, active) VALUES
                (1, 1, 1200, 'A', 0, 1),
                (2, 2, 2800, 'B', 1, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value) VALUES
                ('category', 1, 'name', 'fr', 'Boissons'),
                ('category', 2, 'name', 'fr', 'Cuisine'),
                ('menu_item', 1, 'name', 'fr', 'Dry Martini'),
                ('menu_item', 2, 'name', 'fr', 'Burger du chef');",
        )
        .unwrap();
    }
    app.login_as(INSZ, pos_core::user::UserRole::Admin);
    Some(app)
}

/// A step that signed (or failed to sign) an event: keep the ticket
/// numbers at once, so a failure later in the run never reuses them.
#[expect(
    clippy::fn_params_excessive_bools,
    clippy::needless_pass_by_value,
    reason = "test helper: the flag names what the call switches and the error comes straight from the result"
)]
fn signed(app: &TestApp, what: &str, success: bool, error: Option<String>) {
    app.save_ticket_numbers();
    assert!(
        success,
        "{what}: {error:?} (after {} live calls)",
        live_requests()
    );
}

fn order(app: &TestApp, table: Option<i32>, lines: &[(i64, i32)]) -> i64 {
    let id = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: if table.is_some() {
                OrderType::DineIn
            } else {
                OrderType::Takeaway
            },
            table_number: table,
            user_insz: INSZ.to_string(),
        },
    )
    .unwrap()
    .id;
    for &(item, qty) in lines {
        do_add_order_line(
            &app.state,
            AddOrderLineInput {
                order_id: id,
                menu_item_id: item,
                quantity: qty,
                modifiers_json: None,
                unit_price_cents: None,
            },
        )
        .unwrap();
    }
    id
}

async fn status_is_operational(app: &TestApp) {
    let status = do_check_fdm_status(&app.state).await.unwrap();
    assert_ne!(status["connected"], Value::Bool(false), "{status}");
}

/// The request as the POS sent it (the variables' `data`).
fn request(event: &FiscalEventRow) -> Value {
    let raw: Value = serde_json::from_str(event.event_data_json.as_deref().unwrap()).unwrap();
    raw.get("data").cloned().unwrap_or(raw)
}

/// The two requests the gate's first check costs: a status and a sale.
#[tokio::test]
#[ignore = "live run against the real FDM: needs PILI_LIVE_FDM_URL and an explicit go-ahead"]
async fn live_fdm_status_and_one_sale() {
    let Some(app) = live_app().await else { return };
    status_is_operational(&app).await;

    let id = order(&app, None, &[(1, 1)]);
    let sale = do_checkout(&app.state, id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    signed(&app, "sale", sale.success, sale.error.clone());
    let ticket = sale.ticket.expect("a sale has a ticket");
    assert!(ticket.verification_url.is_some());
    assert_eq!(ticket.short_signature.as_ref().map(String::len), Some(40));

    app.dump_evidence("LIVE_sale");
    eprintln!("{} live calls", live_requests());
}

/// One operator day, every event signed by the live FDM.
#[tokio::test]
#[ignore = "live run against the real FDM: needs PILI_LIVE_FDM_URL and an explicit go-ahead"]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario read top to bottom, clearer unsplit"
)]
async fn live_fdm_operator_day() {
    let Some(app) = live_app().await else { return };
    record_as("status");
    status_is_operational(&app).await;

    record_as("signWorkIn");
    let r = do_work_in(&app.state, INSZ.into()).await.unwrap();
    signed(&app, "work in (M140)", r.success, r.error);

    // Table 4: an order (M121), its pre-bill (M123), then paid (M110).
    let table = order(&app, Some(4), &[(1, 2), (2, 1)]);
    record_as("signOrder");
    let r = do_sign_table_order(&app.state, table).await;
    signed(&app, "table order (M121)", r.is_ok(), r.err());
    record_as("signPreBill");
    let r = do_sign_pre_bill(&app.state, table).await;
    signed(&app, "pre-bill (M123)", r.is_ok(), r.err());
    record_as("signSale");
    let paid = do_checkout(&app.state, table, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    signed(&app, "sale (M110)", paid.success, paid.error.clone());
    let sale = paid.fiscal_event_id.unwrap();

    record_as("signSale_refund");
    let refund = do_refund_checkout(
        &app.state,
        sale,
        vec![RefundItem {
            line_id: None,
            menu_item_id: 1,
            quantity: 1,
        }],
        INSZ.into(),
    )
    .await
    .unwrap();
    signed(&app, "refund (M111)", refund.success, refund.error);

    record_as("signCopy");
    let copy = do_copy_ticket(&app.state, sale, INSZ.into()).await.unwrap();
    signed(&app, "copy (M160)", copy.success, copy.error);

    record_as("signMoneyInOut");
    let r = do_money_in_out(
        &app.state,
        INSZ.into(),
        5000,
        MoneyDirection::In,
        "Fond".into(),
        DrawerAfter::Leave,
    )
    .await
    .unwrap();
    signed(&app, "money in (M130)", r.success, r.error);
    record_as("signDrawerOpen");
    let r = do_open_drawer_fiscal(&app.state, INSZ.into())
        .await
        .unwrap();
    signed(&app, "drawer open (M131)", r.success, r.error);
    record_as("signMoneyInOut_declaration");
    let r = do_money_in_out(
        &app.state,
        INSZ.into(),
        7400,
        MoneyDirection::Declaration,
        "Comptage".into(),
        DrawerAfter::Leave,
    )
    .await
    .unwrap();
    signed(&app, "cash count (M133)", r.success, r.error);

    // Training (M171), then back to normal.
    app.state.config.lock().unwrap().training_mode = true;
    let id = order(&app, None, &[(1, 1)]);
    record_as("signSale_training");
    let training = do_checkout(&app.state, id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    signed(
        &app,
        "training sale (M171)",
        training.success,
        training.error,
    );
    app.state.config.lock().unwrap().training_mode = false;

    record_as("signReportTurnoverX");
    let x = do_generate_x_report(&app.state, INSZ.into()).await.unwrap();
    signed(&app, "X (M180)", x.success, x.error);
    record_as("signReportUserX");
    let ux = do_generate_user_x_report(&app.state, INSZ.into())
        .await
        .unwrap();
    signed(&app, "user X (M182)", ux.success, ux.error);
    record_as("signReportTurnoverZ+signReportUserZ");
    let z = do_generate_z_report(&app.state, INSZ.into()).await.unwrap();
    signed(&app, "Z (M184)", z.success, z.error);

    record_as("signWorkOut");
    let r = do_work_out(&app.state, INSZ.into()).await.unwrap();
    signed(&app, "work out (M141)", r.success, r.error);

    app.dump_evidence("LIVE_day");

    // ── What the live FDM answered ──────────────────────────────
    let events = app.fiscal_events();
    let labels: Vec<&str> = events
        .iter()
        .map(|e| e.event_label.as_deref().unwrap())
        .collect();
    assert_eq!(
        labels,
        [
            "S", // work in
            "P", "P", // order, pre-bill
            "N", "N", // sale, refund
            "C", // copy
            "F", "F", "F", // money in, drawer, count
            "T", // training sale
            "R", "R", "R", "R", // X, user X, Z (turnover + user)
            "S", // work out
        ],
        "{labels:?}"
    );

    let fdm_id = events[0].fdm_id.clone().expect("fdmId");
    let mut last_per_label: HashMap<&str, i64> = HashMap::new();
    let mut last_total = 0;
    for (e, label) in events.iter().zip(&labels) {
        assert_eq!(e.fdm_id.as_ref(), Some(&fdm_id), "{label}: one FDM");
        let event = e.event_counter.unwrap();
        let total = e.total_counter.unwrap();
        if let Some(previous) = last_per_label.insert(label, event) {
            assert!(
                event > previous,
                "{label}: counter {event} after {previous}"
            );
        }
        assert!(
            total > last_total,
            "total counter {total} after {last_total}"
        );
        last_total = total;

        let is_n = *label == "N";
        assert_eq!(
            e.short_signature.is_some(),
            is_n,
            "{label}: short signature on N only"
        );
        let response: Value =
            serde_json::from_str(e.fdm_response_json.as_deref().unwrap()).unwrap();
        assert_eq!(
            response["verificationUrl"].is_string(),
            is_n,
            "{label}: verification URL on N only: {response}"
        );
    }

    // The refund and the copy cite the sale the FDM signed.
    let sale_event = &events[3];
    for (what, e) in [("refund", &events[4]), ("copy", &events[5])] {
        let cited = &request(e)["fdmRef"];
        assert_eq!(cited["fdmId"], Value::String(fdm_id.clone()), "{what}");
        assert_eq!(
            cited["totalCounter"].as_i64(),
            sale_event.total_counter,
            "{what} cites the sale: {cited}"
        );
    }
    eprintln!("{} live calls", live_requests());
}

/// One condition switched on in module2's Developer tab (buffer full,
/// FDM locked, buffer near full, retry count): what the POS gets from
/// a status query and a sale. `PILI_LIVE_CONDITION` names the file
/// written to `UC_EVIDENCE_DIR`; `PILI_LIVE_EXPECT`, when set, is a
/// code that must reach the POS (in the status, or in the refusal of
/// the sale). 2 calls.
#[tokio::test]
#[ignore = "live run against the real FDM: needs PILI_LIVE_FDM_URL and an explicit go-ahead"]
async fn live_fdm_simulated_condition() {
    let Some(app) = live_app().await else { return };
    let condition = std::env::var("PILI_LIVE_CONDITION").unwrap_or_else(|_| "condition".into());

    record_as(&format!("status_{condition}"));
    let status = do_check_fdm_status(&app.state).await.unwrap();
    let id = order(&app, None, &[(1, 1)]);
    record_as(&format!("signSale_{condition}"));
    let sale = do_checkout(&app.state, id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    app.save_ticket_numbers();
    let signed = sale
        .fiscal_event_id
        .and_then(|_| app.fiscal_events().pop())
        .and_then(|e| e.fdm_response_json)
        .map(|raw| serde_json::from_str::<Value>(&raw).unwrap());

    let record = serde_json::json!({
        "condition": condition,
        "status": status,
        "sale": {
            "success": sale.success,
            "error": sale.error,
            "signedResponse": signed,
        },
    });
    eprintln!("{}", serde_json::to_string_pretty(&record).unwrap());
    if let Ok(dir) = std::env::var("UC_EVIDENCE_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        let path = std::path::Path::new(&dir).join(format!("LIVE_condition_{condition}.json"));
        std::fs::write(path, serde_json::to_string_pretty(&record).unwrap()).unwrap();
    }

    if let Ok(code) = std::env::var("PILI_LIVE_EXPECT") {
        let seen = record.to_string();
        assert!(seen.contains(&code), "{code} did not reach the POS");
    }
    eprintln!("{} live calls", live_requests());
}

/// What the FDM answers outside the happy path, for the mock's
/// fixtures (`PILI_LIVE_RECORD_DIR`): the capitalised `Status`
/// spelling, no token, a wrong token, a malformed query, the Q110
/// multi-language status, an unknown posId (refused) and a posDateTime
/// with microseconds (reported, not asserted). 7 calls.
#[tokio::test]
#[ignore = "live run against the real FDM: needs PILI_LIVE_FDM_URL and an explicit go-ahead"]
async fn live_fdm_protocol_edges() {
    let Some(app) = live_app().await else { return };
    let config = app.state.config.lock().unwrap().clone();
    let token = std::env::var("PILI_LIVE_FDM_TOKEN").unwrap_or_default();
    let http = reqwest::Client::new();
    let post = |body: Value, auth: Option<String>| {
        let mut request = http.post(&config.fdm_url).json(&body);
        if let Some(auth) = auth {
            request = request.header("Authorization", auth);
        }
        request.send()
    };
    let status = |field: &str| {
        serde_json::json!({ "query": format!(
            "query {{ {field}(language: FR) {{ device {{ fdmId fdmSwVersion fdmDateTime bufferCapacityUsed }} initialized informations {{ message extensions {{ category code showPos }} }} warnings {{ message extensions {{ category code showPos }} }} errors {{ message extensions {{ category code showPos }} }} }} }}"
        ) })
    };

    record_as("Status_capitalized");
    post(status("Status"), Some(format!("Bearer {token}")))
        .await
        .unwrap();
    record_as("status_no_token");
    post(status("status"), None).await.unwrap();
    record_as("status_wrong_token");
    post(status("status"), Some("Bearer not-the-token".into()))
        .await
        .unwrap();
    record_as("other_malformed");
    post(
        serde_json::json!({ "query": "query { nope }" }),
        Some(format!("Bearer {token}")),
    )
    .await
    .unwrap();

    record_as("status_multi_lang");
    let multi = pos_fiscal::fdm_client::FdmClient::from_config(&config)
        .status_multi_lang()
        .await;
    eprintln!(
        "multi-language status: {}",
        if multi.is_ok() { "ok" } else { "refused" }
    );

    let booking = pos_fiscal::event::Booking {
        period_id: uuid::Uuid::new_v4().to_string(),
        date: pos_fiscal::event::fdm_now()[..10].to_string(),
    };
    let mut unknown = config.clone();
    unknown.pos_id = "CPOS0039999999".into();
    record_as("signWorkIn_unknown_pos");
    let refused = pos_fiscal::fdm_client::FdmClient::from_config(&unknown)
        .sign_work_in(
            pos_fiscal::event::build_work_in_out(&unknown, &ident(), 1, INSZ, &booking),
            Mode::Normal,
        )
        .await;
    assert!(refused.is_err(), "an unknown posId is refused");

    // Microseconds with the Brussels offset of now (the one the POS wrote),
    // so that only the fraction differs from a normal request. RFC 3339
    // allows them and the POS description (posDateTime) asks for the finest
    // detail the POS keeps: module2 refuses them, the Pili FDM signs them.
    // Noted, not asserted.
    let mut input = pos_fiscal::event::build_work_in_out(&config, &ident(), 1, INSZ, &booking);
    let written = &input.common.pos_date_time;
    let offset = &written[written.len() - 6..];
    input.common.pos_date_time = format!("{}.123456{offset}", &written[..19]);
    record_as("signWorkIn_microseconds");
    let microseconds = pos_fiscal::fdm_client::FdmClient::from_config(&config)
        .sign_work_in(input, Mode::Normal)
        .await;
    eprintln!(
        "microseconds: {}",
        match &microseconds {
            Ok(_) => "signed".to_owned(),
            Err(error) => format!("refused ({error})"),
        }
    );
    eprintln!("{} live calls", live_requests());
}

/// The Basic Set use cases the operator day leaves out: a full refund
/// (M111), a partial refund as a separate ticket (M112B), a copy of an
/// order (M161), a work-in in training (M170) and a copy made in
/// training (M172). 9 calls.
#[tokio::test]
#[ignore = "live run against the real FDM: needs PILI_LIVE_FDM_URL and an explicit go-ahead"]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario read top to bottom, clearer unsplit"
)]
async fn live_fdm_basic_set_rest() {
    let Some(app) = live_app().await else { return };
    record_as("status");
    status_is_operational(&app).await;

    // M111: a sale, refunded in full.
    let id = order(&app, None, &[(1, 2), (2, 1)]);
    record_as("signSale");
    let sale = do_checkout(&app.state, id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    signed(&app, "sale for M111", sale.success, sale.error.clone());
    let full_sale = sale.fiscal_event_id.unwrap();
    record_as("signSale_refund_full");
    let refund = do_refund_checkout(
        &app.state,
        full_sale,
        vec![
            RefundItem {
                line_id: None,
                menu_item_id: 1,
                quantity: 2,
            },
            RefundItem {
                line_id: None,
                menu_item_id: 2,
                quantity: 1,
            },
        ],
        INSZ.into(),
    )
    .await
    .unwrap();
    signed(&app, "full refund (M111)", refund.success, refund.error);

    // M112B: a sale, one of its items refunded on a separate ticket.
    let id = order(&app, None, &[(1, 2)]);
    record_as("signSale");
    let sale = do_checkout(&app.state, id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    signed(&app, "sale for M112B", sale.success, sale.error.clone());
    let partial_sale = sale.fiscal_event_id.unwrap();
    record_as("signSale_refund_partial");
    let refund = do_refund_checkout(
        &app.state,
        partial_sale,
        vec![RefundItem {
            line_id: None,
            menu_item_id: 1,
            quantity: 1,
        }],
        INSZ.into(),
    )
    .await
    .unwrap();
    signed(&app, "partial refund (M112B)", refund.success, refund.error);

    // M161: a table order, then a copy of it.
    let table = order(&app, Some(7), &[(2, 1)]);
    record_as("signOrder");
    let r = do_sign_table_order(&app.state, table).await;
    signed(&app, "order for M161", r.is_ok(), r.err());
    let signed_order = app.fiscal_events().last().unwrap().id;
    record_as("signCopy_order");
    let copy = do_copy_ticket(&app.state, signed_order, INSZ.into())
        .await
        .unwrap();
    signed(&app, "copy of the order (M161)", copy.success, copy.error);

    // M170 and M172: training on, a work-in, then a copy of the M111 sale.
    app.state.config.lock().unwrap().training_mode = true;
    record_as("signWorkIn_training");
    let r = do_work_in(&app.state, INSZ.into()).await.unwrap();
    signed(&app, "work in in training (M170)", r.success, r.error);
    record_as("signCopy_training");
    let copy = do_copy_ticket(&app.state, full_sale, INSZ.into())
        .await
        .unwrap();
    signed(&app, "copy in training (M172)", copy.success, copy.error);
    app.state.config.lock().unwrap().training_mode = false;

    app.dump_evidence("LIVE_rest");

    // ── What the live FDM answered ──────────────────────────────
    let events = app.fiscal_events();
    let labels: Vec<&str> = events
        .iter()
        .map(|e| e.event_label.as_deref().unwrap())
        .collect();
    assert_eq!(
        labels,
        ["N", "N", "N", "N", "P", "C", "T", "T"],
        "{labels:?}"
    );
    let cites = |event: &FiscalEventRow, cited: &FiscalEventRow, what: &str| {
        let fdm_ref = &request(event)["fdmRef"];
        let fdm_ref = if fdm_ref.is_null() {
            &request(event)["fdmRefs"][0]
        } else {
            fdm_ref
        };
        assert_eq!(
            fdm_ref["totalCounter"].as_i64(),
            cited.total_counter,
            "{what} cites its event: {fdm_ref}"
        );
    };
    cites(&events[1], &events[0], "full refund");
    cites(&events[3], &events[2], "partial refund");
    cites(&events[5], &events[4], "copy of the order");
    cites(&events[7], &events[0], "copy in training");
    eprintln!("{} live calls", live_requests());
}

/// module2 over HTTPS (port 443, mTLS), straight to the FDM, 1 s
/// between calls: the CA alone (no client certificate), a wrong CA,
/// then the full setup for a status and a sale, and one raw status to
/// read module2's `info.https`. The certificates come from
/// manual.module2.be ("Download losse certificaten"), in
/// `PILI_LIVE_TLS_DIR` (default `target/live-fdm/mtls`: `ca.crt`,
/// `client.crt`, `client.key`). About 5 calls.
#[tokio::test]
#[ignore = "live run against the real FDM: needs PILI_LIVE_FDM_URL and an explicit go-ahead"]
async fn live_fdm_https_mtls() {
    let Some(url) = live_url() else { return };
    let https = url.replacen("http://", "https://", 1);
    let dir = std::env::var("PILI_LIVE_TLS_DIR").unwrap_or_else(|_| {
        common::fixtures::workspace_root()
            .join("target/live-fdm/mtls")
            .to_string_lossy()
            .into_owned()
    });
    let file = |name: &str| format!("{dir}/{name}");
    let pause = || tokio::time::sleep(std::time::Duration::from_millis(1000));
    let Some(app) = live_app().await else { return };
    let set = |ca: Option<String>, client: bool| {
        let mut config = app.state.config.lock().unwrap();
        config.fdm_url = https.clone();
        config.fdm_ca_file = ca;
        config.fdm_client_cert_file = client.then(|| file("client.crt"));
        config.fdm_client_key_file = client.then(|| file("client.key"));
    };

    // The CA alone. module2's simulator answers without a client
    // certificate too (2026-09-27): noted, not asserted.
    set(Some(file("ca.crt")), false);
    let without_client = do_check_fdm_status(&app.state).await.unwrap();
    eprintln!("without a client certificate: {without_client}");
    pause().await;

    // A wrong CA: the POS refuses the FDM's certificate.
    let wrong_ca = format!(
        "{}/crates/pos-fiscal/tests/fixtures/module2_tls/server.crt",
        common::fixtures::workspace_root().display()
    );
    set(Some(wrong_ca), true);
    let refused = do_check_fdm_status(&app.state).await.unwrap();
    eprintln!("with a wrong CA: {refused}");
    assert_eq!(refused["connected"], Value::Bool(false), "{refused}");
    assert!(
        refused["error"]
            .as_str()
            .is_some_and(|e| e.starts_with("FDM_CERTIFICATE_REFUSED")),
        "{refused}"
    );
    pause().await;

    // The full setup.
    set(Some(file("ca.crt")), true);
    let status = do_check_fdm_status(&app.state).await.unwrap();
    assert_ne!(status["connected"], Value::Bool(false), "{status}");
    pause().await;
    let id = order(&app, None, &[(1, 1)]);
    let sale = do_checkout(&app.state, id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    signed(&app, "sale over HTTPS", sale.success, sale.error.clone());
    pause().await;

    // module2 says whether it received the request encrypted.
    let tls = pos_fiscal::fdm_tls::client_config(
        &file("ca.crt"),
        Some((&file("client.crt"), &file("client.key"))),
        None,
    )
    .unwrap();
    let raw: Value = reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .build()
        .unwrap()
        .post(&https)
        .header(
            "Authorization",
            format!(
                "Bearer {}",
                std::env::var("PILI_LIVE_FDM_TOKEN").unwrap_or_default()
            ),
        )
        .json(&serde_json::json!({ "query": "query { status { initialized } }" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    eprintln!("module2 info: {}", raw["info"]["https"]);
    assert_eq!(raw["info"]["https"], Value::Bool(true), "{}", raw["info"]);

    app.dump_evidence("LIVE_https");
    eprintln!("HTTPS: status, sale and raw status signed over mTLS");
}

/// The software identity of the Linux shell at version 1.0.0.
fn ident() -> pos_fiscal::identity::SoftwareIdentity {
    pos_fiscal::identity::SoftwareIdentity::new("pili-pos/1.0.0").unwrap()
}
