//! Tests of the online orders facade (engine modules hubrise, webshop):
//!
//! - contract tests: every output type of the domain is built from a real engine value (an
//!   ingested webshop order, the link status, a signed online order, all against the in-process
//!   pili-api mock of the testkit and the admission FDM mock) and converted with `convert::out`;
//!   the engine's serde form and the record's must be equal. Hand-built values cover what a real
//!   run leaves empty (every `Attention` variant, discounts, every status field). Input types are
//!   checked field by field.
//! - wiring tests: every one of the 17 methods called on an engine opened by
//!   `support::open_seeded` (no operator is signed in, the FFI has no login yet in this card: a
//!   method that needs one answers its coded refusal, never `Internal`).
//!
//! No test reaches a real pili-api or `HubRise` host: only the testkit mock and refusals.

use pos_engine::commands::hubrise as engine_hubrise;
use pos_engine::commands::online_options::WebshopOption;
use pos_engine::commands::online_times::{AcceptChoices, AcceptFrom};
use pos_engine::commands::webshop as engine_webshop;
use pos_engine_testkit::pili_api::{PiliApiMock, connected_app, drain_outbox, poller};
use pos_engine_testkit::{PrinterSink, TestApp};
use pos_ffi::PosError;
use pos_ffi::records::common::{
    CheckoutResult, PaymentMethod, PaymentPart, RequestedMedium, TicketDeliveryRequest,
    contract_inp, contract_out,
};
use pos_ffi::records::hubrise as rec;
use pos_fiscal::payment::PaymentPart as EnginePaymentPart;
use pos_pili_api::poller::poll_once;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json, to_value};

use crate::support::{self, MANAGER_INSZ};

const CASHIER: &str = "12345678958";
const MANAGER: &str = "85073003328";

// ───────────────────────────── helpers ─────────────────────────────

fn json_of<T: Serialize>(v: &T) -> Value {
    to_value(v).expect("serialize")
}

/// Engine value to FFI record through `convert::out`; the two serde forms must be equal.
fn out_equal<E: Serialize, F: Serialize + DeserializeOwned>(engine: &E) -> F {
    let record: F = contract_out(engine).unwrap_or_else(|e| panic!("convert::out: {e}"));
    assert_eq!(
        json_of(engine),
        json_of(&record),
        "engine vs FFI serde form"
    );
    record
}

/// FFI record to engine value through `convert::inp`.
fn inp<F: Serialize, E: DeserializeOwned>(record: &F) -> E {
    contract_inp(record).unwrap_or_else(|e| panic!("convert::inp: {e}"))
}

/// Whether `value` (an extra key added) is refused by the record `F`.
fn refuses_unknown_key<F: DeserializeOwned>(mut value: Value) -> bool {
    value["unexpected_key"] = json!(1);
    serde_json::from_value::<F>(value).is_err()
}

fn coded<T: std::fmt::Debug>(r: Result<T, PosError>) -> String {
    match r.expect_err("an error") {
        PosError::Coded { code, .. } => code,
        other => panic!("expected a coded refusal, got {other:?}"),
    }
}

/// The code a refused `CheckoutResult` carries.
fn refusal(result: &CheckoutResult) -> String {
    assert!(!result.success, "{result:?}");
    assert_eq!(result.fiscal_event_id, None);
    result.error.clone().expect("an error code")
}

fn assert_coded<T: std::fmt::Debug>(r: Result<T, PosError>, expected: &str) {
    let got = coded(r);
    assert_eq!(got, expected);
}

/// A linked app (pili-api mock), signing on the admission FDM mock
/// with a recording printer, the cashier logged in.
struct World {
    app: TestApp,
    _db: tempfile::TempDir,
    mock: PiliApiMock,
    _printer: PrinterSink,
}

async fn world() -> World {
    let (app, db, mock) = connected_app().await;
    app.use_admission_mock().await;
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    app.login_as(CASHIER, pos_core::user::UserRole::Cashier);
    World {
        app,
        _db: db,
        mock,
        _printer: printer,
    }
}

impl World {
    /// Inject a template and let the POS fetch it: the local order id and the `HubRise` id.
    async fn order(&self, template: &str) -> (i64, String) {
        let hr = self.mock.inject(template);
        let hr_id = hr["id"].as_str().unwrap().to_owned();
        self.poll().await;
        let id = self
            .app
            .state
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT id FROM orders WHERE hubrise_order_id = ?1",
                [&hr_id],
                |r| r.get(0),
            )
            .unwrap();
        (id, hr_id)
    }

    async fn poll(&self) {
        poll_once(&poller(&self.app)).await.unwrap();
    }

    /// An accepted order, then cancelled by the platform.
    async fn cancelled_after_acceptance(&self, template: &str) -> i64 {
        let (id, hr_id) = self.order(template).await;
        engine_webshop::do_accept_webshop_order(&self.app.state, id, None)
            .await
            .unwrap();
        drain_outbox(&self.app).await;
        self.mock.update(&hr_id, &json!({ "status": "cancelled" }));
        self.poll().await;
        id
    }

    fn manager(&self) {
        self.app.login_as(MANAGER, pos_core::user::UserRole::Admin);
    }
}

// ───────────────────────────── contract: the board ─────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn ingested_webshop_orders_convert_with_their_resolution() {
    let w = world().await;
    for template in [
        "deliveroo_prepaid",
        "ubereats_prepaid",
        "webshop_online",
        "webshop_cash_collection",
        "webshop_cash_delivery",
        "eat_in",
    ] {
        w.mock.inject(template);
    }
    // A product pili-api could not match.
    w.mock.inject_body(
        pos_hubrise_mock::builders::OrderBuilder::new("Uber Eats", "collection")
            .item("NOPE-1", "Inconnu", 100, 1)
            .paid_by("UBER_EATS", "Uber Eats")
            .build(),
    );
    w.poll().await;

    let orders = engine_hubrise::do_list_webshop_orders(&w.app.state).unwrap();
    assert_eq!(orders.len(), 7);
    let records: Vec<rec::WebshopOrderSummary> = out_equal(&orders);
    assert_eq!(records.len(), 7);

    // An order resolved against the menu: lines with their VAT label, options on the board.
    let deliveroo = records
        .iter()
        .find(|o| o.source == "Deliveroo")
        .expect("the platform order");
    assert_eq!(deliveroo.service_type.as_deref(), Some("delivery"));
    assert!(deliveroo.total_cents > 0);
    assert!(
        deliveroo
            .customer_name
            .as_deref()
            .unwrap()
            .starts_with("Alex")
    );
    assert!(deliveroo.items.iter().any(|i| !i.options.is_empty()));
    let state = deliveroo.webshop.as_ref().expect("webshop state");
    assert_eq!(state.resolution, "ok");
    assert_eq!(state.payment_type.as_deref(), Some("APP"));
    assert_eq!(state.fiscal_state, "pending");
    assert!(!state.lines.is_empty());
    assert!(state.lines.iter().any(|l| l.kind == rec::LineKind::Product));

    let delivered = records
        .iter()
        .find(|o| o.customer_address_1.as_deref() == Some("Rue de Test 1"))
        .expect("an order with a delivery address");
    assert_eq!(delivered.customer_postal_code.as_deref(), Some("4000"));
    assert_eq!(delivered.customer_city.as_deref(), Some("Liège"));

    // An order the menu cannot place: the reason is an `Attention` the screen translates.
    let unknown = records
        .iter()
        .find(|o| o.service_type.as_deref() == Some("collection") && o.source == "Uber Eats")
        .expect("the unmatched order");
    let state = unknown.webshop.as_ref().unwrap();
    assert_eq!(state.resolution, "needs_review");
    assert!(
        state.attention.contains(&rec::Attention::UnknownProduct {
            sku_ref: "NOPE-1".into()
        }),
        "{:?}",
        state.attention
    );

    // The confirmed time appears on the board once accepted with one.
    let (id, _) = w.order("ubereats_prepaid").await;
    engine_webshop::do_accept_webshop_order(&w.app.state, id, Some("2026-09-30T12:30:00+02:00"))
        .await
        .unwrap();
    let orders = engine_hubrise::do_list_webshop_orders(&w.app.state).unwrap();
    let records: Vec<rec::WebshopOrderSummary> = out_equal(&orders);
    let accepted = records.iter().find(|o| o.id == id).unwrap();
    assert_eq!(accepted.webshop.as_ref().unwrap().fiscal_state, "signed_n");
    assert!(accepted.hubrise_status.is_some());
}

#[test]
fn every_attention_and_warning_variant_converts() {
    use pos_hubrise::webshop::{Attention, Warning};
    let all = vec![
        Attention::UnknownChannel {
            channel: "X".into(),
        },
        Attention::MissingServiceType,
        Attention::NoItems,
        Attention::ItemWithoutRef { name: "n".into() },
        Attention::UnknownProduct {
            sku_ref: "S".into(),
        },
        Attention::UnknownOption {
            sku_ref: "S".into(),
            option_ref: "O".into(),
        },
        Attention::UnknownCharge {
            charge_ref: "C".into(),
        },
        Attention::FractionalQuantity {
            sku_ref: "S".into(),
        },
        Attention::SoldByWeight {
            sku_ref: "S".into(),
        },
        Attention::BadPrice {
            at: "items[0]".into(),
        },
        Attention::VatMismatch {
            at: "items[1]".into(),
            order: "21.0".into(),
            menu: pos_core::vat::VatCode::C,
        },
        Attention::Discount { name: "d".into() },
        Attention::TotalMismatch {
            total_cents: 1000,
            lines_cents: 900,
        },
        Attention::PaymentUnclear {
            paid_cents: 500,
            total_cents: 1000,
        },
        Attention::ChangedAfterSigning,
    ];
    assert_eq!(all.len(), 15);
    let records: Vec<rec::Attention> = out_equal(&all);
    // And back: the engine reads its own variants from the record's serde form.
    let back: Vec<Attention> = inp(&records);
    assert_eq!(back, all);
    assert_eq!(
        json_of(&records[0]),
        json!({"code": "unknown_channel", "channel": "X"})
    );

    let warnings = vec![Warning::PriceDiffers {
        at: "items[0]".into(),
        catalog_cents: 1000,
        charged_cents: 1100,
    }];
    let records: Vec<rec::Warning> = out_equal(&warnings);
    let back: Vec<Warning> = inp(&records);
    assert_eq!(back, warnings);
}

#[test]
fn a_webshop_state_with_discounts_and_charges_converts() {
    use pos_hubrise::webshop::{LineDiscount, LineKind, ResolvedLine, WebshopState};
    let state = WebshopState {
        order_id: 7,
        hubrise_order_id: "hr-7".into(),
        fiscal_reference: "hr-7".into(),
        channel: "Deliveroo".into(),
        channel_kind: Some("platform".into()),
        service_type: Some("delivery".into()),
        payment_mode: Some("prepaid".into()),
        payment_type: Some("APP".into()),
        fiscal_state: "pending".into(),
        resolution: "ok".into(),
        attention: Vec::new(),
        warnings: vec![pos_hubrise::webshop::Warning::PriceDiffers {
            at: "items[0]".into(),
            catalog_cents: 1000,
            charged_cents: 1100,
        }],
        lines: vec![
            ResolvedLine {
                kind: LineKind::Product,
                menu_item_id: 3,
                name: "Maki saumon".into(),
                quantity: 2,
                unit_price_cents: 1000,
                vat_code: pos_core::vat::VatCode::C,
                department_id: "FOOD".into(),
                department_name: "Cuisine".into(),
                discounts: vec![LineDiscount {
                    grouping_id: 1,
                    id: "discount:1".into(),
                    name: "Bienvenue".into(),
                    amount_cents: -200,
                }],
            },
            ResolvedLine {
                kind: LineKind::Charge,
                menu_item_id: 9,
                name: "Livraison".into(),
                quantity: 1,
                unit_price_cents: 250,
                vat_code: pos_core::vat::VatCode::A,
                department_id: "FOOD".into(),
                department_name: "Cuisine".into(),
                discounts: Vec::new(),
            },
        ],
    };
    let record: rec::WebshopState = out_equal(&state);
    // `discounts` is left out when empty, like the engine's JSON, and read back as empty.
    assert!(json_of(&record)["lines"][1].get("discounts").is_none());
    assert_eq!(record.lines[0].discounts[0].amount_cents, -200);
    assert_eq!(record.lines[1].kind, rec::LineKind::Charge);
    assert!(refuses_unknown_key::<rec::WebshopState>(json_of(&record)));
    assert!(refuses_unknown_key::<rec::ResolvedLine>(json_of(
        &record.lines[0]
    )));
    assert!(refuses_unknown_key::<rec::LineDiscount>(json_of(
        &record.lines[0].discounts[0]
    )));
}

#[test]
fn a_webshop_order_item_and_summary_convert_with_every_option_set() {
    let item = engine_hubrise::WebshopOrderItem {
        product_name: "Maki saumon".into(),
        quantity: 2,
        unit_price_cents: 550,
        line_total_cents: 1100,
        options: vec![
            WebshopOption {
                name: "Sauce soja".into(),
                name_zh: Some("酱油".into()),
                quantity: 2,
                removed: false,
            },
            WebshopOption {
                name: "Wasabi".into(),
                name_zh: None,
                quantity: 1,
                removed: true,
            },
        ],
        customer_notes: Some("sans gingembre".into()),
        product_name_zh: Some("三文鱼寿司".into()),
    };
    let record: rec::WebshopOrderItem = out_equal(&item);
    assert_eq!(record.options.len(), 2);
    assert_eq!(record.options[0].quantity, 2);
    assert!(record.options[1].removed && !record.options[0].removed);
    assert!(refuses_unknown_key::<rec::WebshopOption>(json_of(
        &record.options[0]
    )));
    assert_eq!(record.product_name_zh.as_deref(), Some("三文鱼寿司"));
    assert!(refuses_unknown_key::<rec::WebshopOrderItem>(json_of(
        &record
    )));

    let summary = engine_hubrise::WebshopOrderSummary {
        id: 5,
        hubrise_order_id: Some("hr-5".into()),
        order_number: Some("4821".into()),
        status: "open".into(),
        hubrise_status: Some("new".into()),
        source: "Website".into(),
        service_type: Some("collection".into()),
        total_cents: 1100,
        created_at: "2026-09-30 11:00:00".into(),
        items: vec![item],
        customer_notes: Some("sonner".into()),
        customer_name: Some("Alex Test".into()),
        customer_phone: Some("+32400000000".into()),
        phone_access_code: Some("4321".into()),
        extras: vec![pos_hubrise::pili_fields::ExtraLabel {
            name: "Baguettes".into(),
            name_zh: "筷子".into(),
            name_en: "Chopsticks".into(),
        }],
        cash_tendered_cents: Some(5000),
        cash_change_cents: Some(3900),
        confirmed_time: Some("2026-09-30T12:30:00Z".into()),
        requested_time: Some("2026-09-30T12:15:00Z".into()),
        customer_address_1: Some("Rue de Test 1".into()),
        customer_address_2: Some("2e".into()),
        customer_postal_code: Some("4000".into()),
        customer_city: Some("Liege".into()),
        answer_by: Some("2026-09-30T11:03:00Z".into()),
        accept_choices: Some(AcceptChoices {
            from: AcceptFrom::Now,
            minutes: vec![20, 30],
            proposed: 30,
        }),
        delay_choices: vec![4, 6, 10],
        can_cancel: true,
        kitchen_slip_missing: true,
        webshop: None,
    };
    let record: rec::WebshopOrderSummary = out_equal(&summary);
    assert_eq!(record.order_number.as_deref(), Some("4821"));
    assert_eq!(
        record.requested_time.as_deref(),
        Some("2026-09-30T12:15:00Z")
    );
    assert_eq!(record.customer_address_2.as_deref(), Some("2e"));
    assert_eq!(record.webshop, None);
    assert_eq!(record.extras[0].name_zh, "筷子");
    let choices = record.accept_choices.clone().unwrap();
    assert_eq!(choices.from, rec::AcceptFrom::Now);
    let promised: rec::AcceptFrom = out_equal(&AcceptFrom::Promised);
    assert_eq!(promised, rec::AcceptFrom::Promised);
    assert!(refuses_unknown_key::<rec::AcceptChoices>(json_of(&choices)));
    assert!(refuses_unknown_key::<rec::ExtraLabel>(json_of(
        &record.extras[0]
    )));
    assert!(refuses_unknown_key::<rec::WebshopOrderSummary>(json_of(
        &record
    )));
}

// ───────────────────────────── contract: the link status ─────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn the_status_converts_from_a_real_pull() {
    let w = world().await;
    w.mock.inject("deliveroo_prepaid");
    w.poll().await;

    let status = engine_hubrise::do_online_orders_status(&w.app.state).unwrap();
    assert!(status.configured);
    assert!(status.outbox.pending > 0, "the acknowledgement is queued");
    let record: rec::OnlineOrdersStatus = out_equal(&status);
    assert!(record.configured && !record.auth_error);
    assert_eq!(record.sync.order_seq, 1);
    assert!(record.sync.last_ok_at.is_some());
    assert_eq!(record.outbox.pending, status.outbox.pending);
    assert_eq!(record.failed_orders, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_catalog_export_converts_from_a_real_export() {
    let w = world().await;
    w.app
        .login_as("85073003328", pos_core::user::UserRole::Admin);
    let outcome = engine_hubrise::do_export_catalog(&w.app.state)
        .await
        .unwrap();
    let record: rec::CatalogExportOutcome = out_equal(&outcome);
    // The content hash of the catalog (contract v1.1, section 5).
    assert_eq!(record.catalog_version, outcome.catalog_version);
    assert_eq!(record.catalog_version.as_ref().map(String::len), Some(64));
    assert!(record.products > 0);
    assert_eq!(record.issue_count, 0);
    assert!(refuses_unknown_key::<rec::CatalogExportOutcome>(json_of(
        &record
    )));
    let issue: rec::CatalogIssue = out_equal(&pos_pili_api::types::CatalogIssue {
        key: Some("pos-i1".into()),
        message: "no name".into(),
    });
    assert!(refuses_unknown_key::<rec::CatalogIssue>(json_of(&issue)));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_menu_sync_converts_from_a_real_pass_and_status() {
    let w = world().await;
    w.app
        .login_as("85073003328", pos_core::user::UserRole::Admin);
    let outcome = pos_engine::commands::menu_sync::do_sync_catalog_now(&w.app.state)
        .await
        .unwrap();
    assert!(outcome.baseline_sent);
    let record: rec::CatalogSyncOutcome = out_equal(&outcome);
    assert!(refuses_unknown_key::<rec::CatalogSyncOutcome>(json_of(
        &record
    )));
    let status = pos_engine::commands::menu_sync::do_catalog_sync_status(&w.app.state).unwrap();
    assert!(status.configured);
    let record: rec::CatalogSyncStatus = out_equal(&status);
    assert_eq!(record.baseline, "done");
    assert!(refuses_unknown_key::<rec::CatalogSyncStatus>(json_of(
        &record
    )));
    let refused: rec::RefusedChange = out_equal(&pos_pili_api::catalog_status::RefusedChange {
        origin: "dashboard".into(),
        entity: "item".into(),
        key: "d-1".into(),
        name: Some("Poké".into()),
        field: "vat_eat_in".into(),
        value: Some("\"E\"".into()),
        outcome: "invalid".into(),
        reason: Some("vat_code".into()),
        at: Some("2026-12-12 10:00:00".into()),
    });
    assert!(refuses_unknown_key::<rec::RefusedChange>(json_of(&refused)));
}

#[test]
fn a_status_with_every_field_set_converts() {
    let status = engine_hubrise::OnlineOrdersStatus {
        configured: true,
        auth_error: true,
        sync: pos_pili_api::sync_state::Health {
            order_seq: 42,
            last_ok_at: Some("2026-12-12 11:00:00".into()),
            last_error: Some("boom".into()),
            auth_error_at: Some("2026-12-12 10:00:00".into()),
            catalog_exported_at: Some("2026-12-12 09:00:00".into()),
            catalog_version: Some("v3".into()),
            catalog_export_error: Some("413".into()),
        },
        outbox: pos_hubrise::outbox::Backlog {
            pending: 3,
            parked: 1,
        },
        outbox_error: Some("429".into()),
        failed_orders: 2,
        stale_orders: 4,
    };
    let record: rec::OnlineOrdersStatus = out_equal(&status);
    assert_eq!(record.sync.last_error.as_deref(), Some("boom"));
    assert_eq!(record.sync.catalog_version.as_deref(), Some("v3"));
    assert_eq!(record.failed_orders, 2);
    assert_eq!(record.stale_orders, 4);
    assert!(refuses_unknown_key::<rec::OnlineOrdersStatus>(json_of(
        &record
    )));
    assert!(refuses_unknown_key::<rec::PiliApiHealth>(json_of(
        &record.sync
    )));
    assert!(refuses_unknown_key::<rec::Backlog>(json_of(&record.outbox)));
}

#[tokio::test(flavor = "multi_thread")]
async fn channels_convert_both_ways() {
    let (app, _db, _mock) = connected_app().await;
    app.login_as(MANAGER, pos_core::user::UserRole::Admin);
    let channel = rec::Channel {
        channel: "foodora".into(),
        kind: "platform".into(),
        payment_type: "APP".into(),
        charge_policy: "exclude".into(),
    };
    let engine: pos_hubrise::webshop::Channel = inp(&channel);
    assert_eq!(engine.channel, "foodora");
    assert_eq!(engine.kind, "platform");
    assert_eq!(engine.payment_type, "APP");
    assert_eq!(engine.charge_policy, "exclude");
    engine_hubrise::do_set_channel(&app.state, &engine).unwrap();

    let listed = engine_hubrise::do_list_channels(&app.state).unwrap();
    let records: Vec<rec::Channel> = out_equal(&listed);
    assert!(records.contains(&channel), "{records:?}");
    assert!(records.len() >= 2, "the seeded channels and the new one");
    assert!(refuses_unknown_key::<rec::Channel>(json_of(&channel)));
}

// ───────────────────────────── contract: signing online orders ─────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn accepting_handing_over_refunding_and_closing_convert() {
    let w = world().await;

    // Prepaid: the sale is signed at acceptance.
    let (prepaid, _) = w.order("deliveroo_prepaid").await;
    let accepted = engine_webshop::do_accept_webshop_order(
        &w.app.state,
        prepaid,
        Some("2026-09-30T12:30:00+02:00"),
    )
    .await
    .unwrap();
    let record: rec::AcceptResult = out_equal(&accepted);
    assert_eq!(record.fiscal_state, "signed_n");
    assert_eq!(record.fiscal_event_id, accepted.fiscal_event_id);
    assert!(record.kitchen_printed);
    let sale = record.sale.as_ref().expect("the sale");
    assert!(sale.success, "{:?}", sale.error);
    assert!(sale.ticket.is_some());
    assert!(refuses_unknown_key::<rec::AcceptResult>(json_of(&record)));

    // Unpaid: registered (P) at acceptance, collected at handover.
    let (unpaid, _) = w.order("webshop_cash_collection").await;
    let accepted = engine_webshop::do_accept_webshop_order(&w.app.state, unpaid, None)
        .await
        .unwrap();
    let record: rec::AcceptResult = out_equal(&accepted);
    assert_eq!(record.fiscal_state, "signed_p");
    assert_eq!(record.sale, None);
    let handover = engine_webshop::do_handover_webshop_order(
        &w.app.state,
        unpaid,
        &[EnginePaymentPart::cash()],
        None,
    )
    .await
    .unwrap();
    let record: CheckoutResult = out_equal(&handover);
    assert!(record.success, "{:?}", record.error);

    // Cancelled by the platform after the N: a manager refunds it.
    let cancelled = w.cancelled_after_acceptance("ubereats_prepaid").await;
    w.manager();
    let refund = engine_webshop::do_refund_webshop_order(&w.app.state, cancelled, MANAGER, None)
        .await
        .unwrap();
    let record: CheckoutResult = out_equal(&refund);
    assert!(record.success, "{:?}", record.error);

    // Cancelled after the P: closed by corrections and an N at 0,00.
    w.app.login_as(CASHIER, pos_core::user::UserRole::Cashier);
    let cancelled = w.cancelled_after_acceptance("webshop_cash_delivery").await;
    let closed = engine_webshop::do_close_cancelled_webshop_order(&w.app.state, cancelled)
        .await
        .unwrap();
    let record: CheckoutResult = out_equal(&closed);
    assert!(record.success, "{:?}", record.error);
}

// ───────────────────────────── inputs, field by field ─────────────────────────────

#[test]
fn the_hubrise_request_records_convert_to_the_engines() {
    let patch: engine_hubrise::PatchStatusRequest = inp(&rec::PatchStatusRequest {
        hubrise_order_id: "hr-1".into(),
        new_status: "in_preparation".into(),
    });
    assert_eq!(patch.hubrise_order_id, "hr-1");
    assert_eq!(patch.new_status, "in_preparation");

    let time: engine_hubrise::SetConfirmedTimeRequest = inp(&rec::SetConfirmedTimeRequest {
        hubrise_order_id: "hr-2".into(),
        confirmed_time: "2026-04-11T11:30:00Z".into(),
    });
    assert_eq!(time.hubrise_order_id, "hr-2");
    assert_eq!(time.confirmed_time, "2026-04-11T11:30:00Z");

    assert!(refuses_unknown_key::<rec::PatchStatusRequest>(
        json!({"hubrise_order_id": "x", "new_status": "y"})
    ));
    assert!(refuses_unknown_key::<rec::SetConfirmedTimeRequest>(
        json!({"hubrise_order_id": "x", "confirmed_time": "y"})
    ));
    // A field left out is refused (no default).
    assert!(
        serde_json::from_value::<rec::PatchStatusRequest>(json!({"hubrise_order_id": "x"}))
            .is_err()
    );
}

#[test]
fn the_webshop_request_records_convert_to_the_engines() {
    let with_time: engine_webshop::AcceptRequest = inp(&rec::AcceptRequest {
        order_id: 4,
        confirmed_time: Some("2026-09-30T12:30:00+02:00".into()),
    });
    assert_eq!(with_time.order_id, 4);
    assert_eq!(
        with_time.confirmed_time.as_deref(),
        Some("2026-09-30T12:30:00+02:00")
    );
    let without: engine_webshop::AcceptRequest = inp(&rec::AcceptRequest {
        order_id: 5,
        confirmed_time: None,
    });
    assert_eq!(without.confirmed_time, None);
    // The default of the engine: an absent key reads as `None`.
    let absent: rec::AcceptRequest = serde_json::from_value(json!({"order_id": 6})).unwrap();
    assert_eq!(absent.confirmed_time, None);

    let handover: engine_webshop::HandoverRequest = inp(&rec::HandoverRequest {
        order_id: 7,
        payments: vec![
            PaymentPart {
                method: PaymentMethod::Cash,
                amount_cents: None,
                eft_payment_id: None,
                gift_voucher_id: None,
            },
            PaymentPart {
                method: PaymentMethod::MealVoucher,
                amount_cents: Some(850),
                eft_payment_id: None,
                gift_voucher_id: None,
            },
        ],
        delivery: Some(TicketDeliveryRequest {
            medium: RequestedMedium::PaperDigital,
            email: Some("client@example.test".into()),
        }),
    });
    assert_eq!(handover.order_id, 7);
    assert_eq!(handover.payments.len(), 2);
    assert_eq!(handover.payments[0], EnginePaymentPart::cash());
    assert_eq!(handover.payments[1].amount_cents, Some(850));
    let delivery = handover.delivery.expect("a delivery request");
    assert_eq!(delivery.email.as_deref(), Some("client@example.test"));
    let bare: rec::HandoverRequest =
        serde_json::from_value(json!({"order_id": 8, "payments": []})).unwrap();
    assert_eq!(bare.delivery, None);

    let cancel: engine_webshop::CancelRequest = inp(&rec::CancelRequest {
        order_id: 6,
        employee_insz: MANAGER.into(),
        pin: Some("4321".into()),
        reason: Some("customer_request".into()),
        delivery: None,
    });
    assert_eq!(
        (cancel.order_id, cancel.employee_insz.as_str()),
        (6, MANAGER)
    );
    assert_eq!(cancel.pin.as_deref(), Some("4321"));
    assert_eq!(cancel.reason.as_deref(), Some("customer_request"));
    assert!(cancel.delivery.is_none());
    let bare: rec::CancelRequest =
        serde_json::from_value(json!({ "order_id": 6, "employee_insz": MANAGER })).unwrap();
    assert_eq!((bare.pin.clone(), bare.reason.clone()), (None, None));
    assert!(refuses_unknown_key::<rec::CancelRequest>(json_of(&bare)));

    let refund: engine_webshop::RefundRequest = inp(&rec::RefundRequest {
        order_id: 9,
        employee_insz: MANAGER.into(),
        delivery: None,
    });
    assert_eq!(refund.order_id, 9);
    assert_eq!(refund.employee_insz, MANAGER);
    assert!(refund.delivery.is_none());
    let bare: rec::RefundRequest =
        serde_json::from_value(json!({"order_id": 1, "employee_insz": "x"})).unwrap();
    assert_eq!(bare.delivery, None);

    assert!(refuses_unknown_key::<rec::AcceptRequest>(
        json!({"order_id": 1})
    ));
    assert!(refuses_unknown_key::<rec::HandoverRequest>(
        json!({"order_id": 1, "payments": []})
    ));
    assert!(refuses_unknown_key::<rec::RefundRequest>(
        json!({"order_id": 1, "employee_insz": "x"})
    ));
}

// ───────────────────────────── wiring: every method ─────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn all_sixteen_methods_answer_on_a_seeded_engine() {
    let t = support::open_seeded().await;
    let e = &t.engine;

    // Not switched on and nobody signed in on this engine: the answers are the engine's refusals.
    assert!(e.hubrise_list_webshop_orders().await.unwrap().is_empty());
    assert_coded(
        e.hubrise_patch_order_status(rec::PatchStatusRequest {
            hubrise_order_id: "hr-1".into(),
            new_status: "in_preparation".into(),
        })
        .await,
        "hubrise_disabled",
    );
    assert_coded(
        e.hubrise_set_confirmed_time(rec::SetConfirmedTimeRequest {
            hubrise_order_id: "hr-1".into(),
            confirmed_time: "2026-04-11T11:30:00Z".into(),
        })
        .await,
        "hubrise_disabled",
    );
    let status = e.online_orders_status().await.unwrap();
    assert!(!status.configured);
    assert_eq!(status.outbox.pending, 0);
    assert_eq!(status.sync.order_seq, 0);
    assert_coded(e.pull_online_orders().await, "hubrise_disabled");
    assert_coded(e.export_catalog().await, "not_logged_in");
    assert_coded(e.sync_catalog_now().await, "not_logged_in");
    assert_coded(e.catalog_sync_status().await, "not_logged_in");
    assert_coded(e.hubrise_list_channels().await, "not_logged_in");
    assert_coded(
        e.hubrise_set_channel(rec::Channel {
            channel: "Just Eat".into(),
            kind: "platform".into(),
            payment_type: "APP".into(),
            charge_policy: "include".into(),
        })
        .await,
        "hubrise_disabled",
    );
    assert_coded(
        e.webshop_accept_order(rec::AcceptRequest {
            order_id: 1,
            confirmed_time: None,
        })
        .await,
        "hubrise_disabled",
    );
    // The signing commands that answer with a `CheckoutResult` refuse inside it.
    let handover = e
        .webshop_handover_order(rec::HandoverRequest {
            order_id: 1,
            payments: vec![PaymentPart {
                method: PaymentMethod::Cash,
                amount_cents: None,
                eft_payment_id: None,
                gift_voucher_id: None,
            }],
            delivery: None,
        })
        .await
        .unwrap();
    assert_eq!(refusal(&handover), "not_logged_in");
    assert_coded(
        e.webshop_reject_order(1, Some("closed".into())).await,
        "hubrise_disabled",
    );
    assert_coded(e.webshop_complete_order(1).await, "not_logged_in");
    let cancelled = e
        .webshop_cancel_order(rec::CancelRequest {
            order_id: 1,
            employee_insz: MANAGER_INSZ.into(),
            pin: Some("4321".into()),
            reason: Some("too_busy".into()),
            delivery: None,
        })
        .await
        .unwrap();
    assert_eq!(refusal(&cancelled), "hubrise_disabled");
    let refund = e
        .webshop_refund_order(rec::RefundRequest {
            order_id: 1,
            employee_insz: MANAGER_INSZ.into(),
            delivery: None,
        })
        .await
        .unwrap();
    assert_eq!(refusal(&refund), "not_logged_in");
    let closed = e.webshop_close_cancelled_order(1).await.unwrap();
    assert_eq!(refusal(&closed), "not_logged_in");
    t.engine.shutdown().await.unwrap();
}
