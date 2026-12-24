//! The JSON of every message, field by field: a change here is a change of
//! the protocol, and an installed handheld would stop understanding the till.

use std::fmt::Debug;

use pos_lan_types::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

#[expect(
    clippy::needless_pass_by_value,
    reason = "every caller builds the value and its JSON in place"
)]
fn golden<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: T, expected: Value) {
    assert_eq!(serde_json::to_value(&value).expect("serializes"), expected);
    assert_eq!(
        serde_json::from_str::<T>(&expected.to_string()).expect("the golden JSON is read back"),
        value
    );
}

/// A request refuses a field it does not know.
fn strict<T: DeserializeOwned + Debug>(mut json: Value) {
    serde_json::from_value::<T>(json.clone()).expect("the golden JSON is read back");
    json["extra"] = json!(1);
    let error = serde_json::from_value::<T>(json)
        .expect_err("an unknown field is refused")
        .to_string();
    assert!(error.contains("extra"), "{error}");
}

/// A response ignores a field it does not know.
fn lenient<T: DeserializeOwned + PartialEq + Debug>(mut json: Value) {
    let value: T = serde_json::from_value(json.clone()).expect("the golden JSON is read back");
    json["extra"] = json!(1);
    assert_eq!(
        serde_json::from_value::<T>(json).expect("the golden JSON is read back"),
        value
    );
}

fn s(text: &str) -> String {
    text.to_string()
}

fn names() -> Names {
    Names {
        name: s("Ramen"),
        fr: Some(s("Ramen")),
        zh: None,
    }
}

fn names_json() -> Value {
    json!({ "name": "Ramen", "fr": "Ramen", "zh": null })
}

fn error() -> ErrorBody {
    ErrorBody::new("pin_locked").with("seconds", 30)
}

fn error_json() -> Value {
    json!({ "code": "pin_locked", "params": { "seconds": "30" } })
}

fn setup() -> PaymentSetup {
    PaymentSetup {
        provider: Provider::WorldlineTap,
        accept_unvalidated: true,
    }
}

fn setup_json() -> Value {
    json!({ "provider": "worldline_tap", "accept_unvalidated": true })
}

fn table() -> TableCard {
    TableCard {
        number: 12,
        label: s("A12"),
        zone: Some(s("A")),
        order_id: Some(7),
        total_cents: 1022,
        line_count: 1,
        opened_at: Some(s("2026-12-24T18:00:00Z")),
        opened_by_initial: Some(s("L")),
        pre_bill_printed: false,
        busy: Some(TableBusy::OnTill),
    }
}

fn table_json() -> Value {
    json!({
        "number": 12, "label": "A12", "zone": "A", "order_id": 7, "total_cents": 1022,
        "line_count": 1, "opened_at": "2026-12-24T18:00:00Z", "opened_by_initial": "L",
        "pre_bill_printed": false, "busy": "on_till"
    })
}

fn order() -> OrderView {
    OrderView {
        order_id: 7,
        table_number: 12,
        label: s("A12"),
        lines: vec![OrderLineView {
            line_id: 3,
            product_id: 4,
            name: s("Ramen"),
            quantity: 2,
            options: vec![s("Epice")],
            note: None,
            total_cents: 1022,
        }],
        total_cents: 1022,
        paid_cents: 22,
        due_cents: 1000,
        unregistered: true,
    }
}

fn order_json() -> Value {
    json!({
        "order_id": 7, "table_number": 12, "label": "A12",
        "lines": [{
            "line_id": 3, "product_id": 4, "name": "Ramen", "quantity": 2,
            "options": ["Epice"], "note": null, "total_cents": 1022
        }],
        "total_cents": 1022, "paid_cents": 22, "due_cents": 1000, "unregistered": true
    })
}

fn document() -> Document {
    Document::from_escpos(&[0x1b, 0x40, 0xff])
}

fn document_json() -> Value {
    json!({ "escpos_base64": "G0D/" })
}

#[test]
fn pairing() {
    let request = json!({
        "secret": "AAAA", "hardware_id": "V3H-1", "hardware_id_source": "typed",
        "model": "V3H", "app_version": "1.0.0"
    });
    golden(
        PairRequest {
            secret: s("AAAA"),
            hardware_id: s("V3H-1"),
            hardware_id_source: HardwareIdSource::Typed,
            model: s("V3H"),
            app_version: s("1.0.0"),
        },
        request.clone(),
    );
    strict::<PairRequest>(request);
    golden(HardwareIdSource::Device, json!("device"));

    let reply = json!({
        "device_id": 1, "device_token": "tok", "device_name": "Salle", "till_name": "Caisse"
    });
    golden(
        PairReply {
            device_id: 1,
            device_token: s("tok"),
            device_name: s("Salle"),
            till_name: s("Caisse"),
        },
        reply.clone(),
    );
    lenient::<PairReply>(reply);
}

#[test]
fn status_staff_and_login() {
    golden(
        StatusReply {
            server_time: s("2026-12-24T18:00:00Z"),
            till_name: s("Caisse"),
            training: false,
            fdm_connected: true,
            payment: setup(),
        },
        json!({
            "server_time": "2026-12-24T18:00:00Z", "till_name": "Caisse", "training": false,
            "fdm_connected": true, "payment": setup_json()
        }),
    );
    golden(setup(), setup_json());
    golden(Provider::None, json!("none"));
    golden(Provider::Simulator, json!("simulator"));

    let member = StaffMember {
        staff_id: s("x1"),
        name: s("Lea"),
        role: StaffRole::Cashier,
    };
    let member_json = json!({ "staff_id": "x1", "name": "Lea", "role": "cashier" });
    golden(member.clone(), member_json.clone());
    golden(
        StaffReply {
            staff: vec![member],
        },
        json!({ "staff": [member_json] }),
    );
    golden(StaffRole::Waiter, json!("waiter"));
    golden(StaffRole::Admin, json!("admin"));

    let login = json!({ "staff_id": "x1", "pin": "1234" });
    golden(
        LoginRequest {
            staff_id: s("x1"),
            pin: s("1234"),
        },
        login.clone(),
    );
    strict::<LoginRequest>(login);
    golden(
        LoginReply {
            session_token: s("tok"),
            name: s("Lea"),
            role: StaffRole::Cashier,
            can_charge: true,
            idle_lock_seconds: 120,
        },
        json!({
            "session_token": "tok", "name": "Lea", "role": "cashier", "can_charge": true,
            "idle_lock_seconds": 120
        }),
    );
    golden(Ack {}, json!({}));
    lenient::<Ack>(json!({}));
    golden(
        ChangesReply {
            tables_rev: s("5"),
            menu_rev: s("9"),
            server_time: s("2026-12-24T18:00:00Z"),
            fdm_connected: true,
            training: false,
        },
        json!({
            "tables_rev": "5", "menu_rev": "9", "server_time": "2026-12-24T18:00:00Z",
            "fdm_connected": true, "training": false
        }),
    );
}

#[test]
fn menu() {
    let option = OptionItem {
        id: 3,
        names: names(),
        price_cents: 50,
    };
    let option_json = json!({ "id": 3, "names": names_json(), "price_cents": 50 });
    let group = OptionGroup {
        id: 2,
        names: names(),
        min: 0,
        max: None,
        options: vec![option.clone()],
    };
    let group_json =
        json!({ "id": 2, "names": names_json(), "min": 0, "max": null, "options": [option_json] });
    let product = MenuProduct {
        id: 4,
        names: names(),
        code: Some(s("R1")),
        price_cents: 1022,
        sold_out: true,
        groups: vec![group.clone()],
    };
    let product_json = json!({
        "id": 4, "names": names_json(), "code": "R1", "price_cents": 1022, "sold_out": true,
        "groups": [group_json]
    });
    let category = MenuCategory {
        id: 1,
        names: names(),
        color: None,
        products: vec![product.clone()],
    };
    let category_json =
        json!({ "id": 1, "names": names_json(), "color": null, "products": [product_json] });
    golden(names(), names_json());
    golden(option, option_json);
    golden(group, group_json);
    golden(product, product_json);
    golden(category.clone(), category_json.clone());
    golden(
        MenuReply {
            menu_rev: s("9"),
            categories: vec![category],
            quick_notes: vec![Names {
                name: s("Sans sel"),
                fr: None,
                zh: Some(s("不要盐")),
            }],
        },
        json!({ "menu_rev": "9", "categories": [category_json], "quick_notes": [{ "name": "Sans sel", "fr": null, "zh": "不要盐" }] }),
    );
}

#[test]
fn tables_and_orders() {
    let zone = Zone {
        letter: s("A"),
        name: None,
    };
    let zone_json = json!({ "letter": "A", "name": null });
    golden(zone.clone(), zone_json.clone());
    golden(table(), table_json());
    golden(TableBusy::PaymentInProgress, json!("payment_in_progress"));
    golden(TableBusy::PaymentUnknown, json!("payment_unknown"));
    golden(
        TablesReply {
            tables_rev: s("5"),
            zones: vec![zone],
            tables: vec![table()],
        },
        json!({ "tables_rev": "5", "zones": [zone_json], "tables": [table_json()] }),
    );
    golden(order().lines[0].clone(), order_json()["lines"][0].clone());
    golden(order(), order_json());
    golden(
        TableOrderReply {
            table: table(),
            order: Some(order()),
        },
        json!({ "table": table_json(), "order": order_json() }),
    );
    lenient::<TableOrderReply>(json!({ "table": table_json(), "order": null }));
}

#[test]
fn send_and_pre_bill() {
    let line = NewLine {
        product_id: 4,
        quantity: 2,
        option_ids: vec![3],
        note: Some(s("Sans sel")),
    };
    let line_json =
        json!({ "product_id": 4, "quantity": 2, "option_ids": [3], "note": "Sans sel" });
    golden(line.clone(), line_json.clone());
    strict::<NewLine>(line_json.clone());
    let send = json!({ "request_id": "r1", "table_number": 12, "lines": [line_json] });
    golden(
        SendRequest {
            request_id: s("r1"),
            table_number: 12,
            lines: vec![line],
        },
        send.clone(),
    );
    strict::<SendRequest>(send);

    golden(Registration::Signed, json!({ "state": "signed" }));
    let pending = json!({ "state": "pending", "code": error_json() });
    golden(Registration::Pending { code: error() }, pending.clone());
    golden(
        SendReply {
            order: order(),
            registered: Registration::Pending { code: error() },
            kitchen_slip: SlipState::NothingToPrint,
        },
        json!({
            "order": order_json(), "registered": pending, "kitchen_slip": "nothing_to_print"
        }),
    );
    golden(SlipState::Printed, json!("printed"));
    golden(SlipState::NoPrinter, json!("no_printer"));
    golden(SlipState::Failed, json!("failed"));

    golden(
        RequestStatusReply {
            state: RequestState::InProgress,
        },
        json!({ "state": "in_progress" }),
    );
    golden(RequestState::Unknown, json!("unknown"));
    golden(RequestState::Done, json!("done"));

    golden(
        PreBillRequest {
            request_id: s("r2"),
        },
        json!({ "request_id": "r2" }),
    );
    strict::<PreBillRequest>(json!({ "request_id": "r2" }));
    golden(document(), document_json());
    golden(
        PreBillReply {
            document: document(),
            kitchen_slip: SlipState::Printed,
            order: order(),
        },
        json!({ "document": document_json(), "kitchen_slip": "printed", "order": order_json() }),
    );
}

#[test]
fn payment_intent() {
    let intent = json!({ "reference": "u1", "order_id": 7, "expected_cents": 1000 });
    golden(
        IntentRequest {
            reference: s("u1"),
            order_id: 7,
            expected_cents: 1000,
        },
        intent.clone(),
    );
    strict::<IntentRequest>(intent);
    golden(
        IntentReply {
            reference: s("u1"),
            amount_cents: 1000,
            payment: setup(),
            language: s("fr"),
        },
        json!({
            "reference": "u1", "amount_cents": 1000, "payment": setup_json(), "language": "fr"
        }),
    );
}

#[test]
fn payment_result() {
    let results = [
        (
            CardResult::Approved {
                amount_cents: 1000,
                card_type: CardType::Debit,
                brand: Some(s("Bancontact")),
                provider_reference: Some(s("p1")),
                authorisation_code: None,
                masked_pan: Some(s("1234")),
            },
            json!({
                "outcome": "approved", "amount_cents": 1000, "card_type": "debit",
                "brand": "Bancontact", "provider_reference": "p1", "authorisation_code": null,
                "masked_pan": "1234"
            }),
        ),
        (
            CardResult::Declined { reason: s("funds") },
            json!({ "outcome": "declined", "reason": "funds" }),
        ),
        (CardResult::Cancelled, json!({ "outcome": "cancelled" })),
        (
            CardResult::NotSent {
                detail: s("restart"),
            },
            json!({ "outcome": "not_sent", "detail": "restart" }),
        ),
        (
            CardResult::Unknown {
                detail: s("no answer"),
            },
            json!({ "outcome": "unknown", "detail": "no answer" }),
        ),
    ];
    for (result, expected) in results {
        golden(result.clone(), expected.clone());
        if result != CardResult::Cancelled {
            strict::<CardResult>(expected.clone());
        }
        let request = json!({ "result": expected });
        golden(ResultRequest { result }, request.clone());
        strict::<ResultRequest>(request);
    }
    golden(CardType::Credit, json!("credit"));
    golden(CardType::Unknown, json!("unknown"));
}

#[test]
fn payment_reply() {
    let sales = [
        (SaleState::NotNeeded, json!({ "state": "not_needed" })),
        (
            SaleState::Signed {
                event_id: 42,
                ticket: document(),
                already_printed: false,
            },
            json!({
                "state": "signed", "event_id": 42, "ticket": document_json(),
                "already_printed": false
            }),
        ),
        (
            SaleState::Pending { code: error() },
            json!({ "state": "pending", "code": error_json() }),
        ),
        (
            SaleState::Remaining { due_cents: 500 },
            json!({ "state": "remaining", "due_cents": 500 }),
        ),
        (
            SaleState::Blocked { code: error() },
            json!({ "state": "blocked", "code": error_json() }),
        ),
    ];
    for (sale, expected) in sales {
        golden(sale.clone(), expected.clone());
        lenient::<SaleState>(expected.clone());
        golden(
            PaymentReply {
                reference: s("u1"),
                status: PaymentStatus::Approved,
                amount_cents: 1000,
                sale,
            },
            json!({
                "reference": "u1", "status": "approved", "amount_cents": 1000, "sale": expected
            }),
        );
    }
    for (status, expected) in [
        (PaymentStatus::Sent, "sent"),
        (PaymentStatus::Declined, "declined"),
        (PaymentStatus::Cancelled, "cancelled"),
        (PaymentStatus::Unknown, "unknown"),
        (PaymentStatus::NotSent, "not_sent"),
    ] {
        golden(status, json!(expected));
    }
    let printed = json!({ "printed_at": "2026-12-24T18:00:00Z" });
    golden(
        PrintedRequest {
            printed_at: s("2026-12-24T18:00:00Z"),
        },
        printed.clone(),
    );
    strict::<PrintedRequest>(printed);
    golden(
        TicketClaimReply {
            already_printed: true,
        },
        json!({ "already_printed": true }),
    );
}

#[test]
fn error_body() {
    golden(error(), error_json());
    lenient::<ErrorBody>(error_json());
}

#[test]
fn document_bytes_round_trip() {
    assert_eq!(document().escpos(), Some(vec![0x1b, 0x40, 0xff]));
    let broken = Document {
        escpos_base64: s("%%"),
    };
    assert_eq!(broken.escpos(), None);
}
