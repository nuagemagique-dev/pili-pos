//! Tests of the bar / kitchen printers facade (engine module `slip_printers`).
//!
//! (a) Contract: the FFI records are the engine's field by field, each language included; an
//! unknown key is a contract error.
//!
//! (b) Wiring on the seeded engine: the list round trip, the refusals, no failed slip at start.

use pos_engine::commands::slip_printers as engine;
use pos_ffi::PosError;
use pos_ffi::records::common::{contract_inp, contract_out};
use pos_ffi::records::slip_printers::{SlipLanguage, SlipPrinter, SlipPrinters, SlipRoute};
use serde_json::json;

use crate::support::{MANAGER_INSZ, MANAGER_PIN};

fn code(err: &PosError) -> &str {
    match err {
        PosError::Coded { code, .. } => code,
        other => panic!("expected a coded error, got {other:?}"),
    }
}

fn printer(id: i64, language: SlipLanguage) -> SlipPrinter {
    SlipPrinter {
        id,
        name: format!("Imprimante {id}"),
        address: format!("192.168.1.{id}:9100"),
        paper_mm: 80,
        language,
    }
}

fn list() -> SlipPrinters {
    SlipPrinters {
        printers: vec![
            printer(1, SlipLanguage::Ticket),
            printer(2, SlipLanguage::Chinese),
            printer(3, SlipLanguage::Both),
        ],
        categories: vec![],
        products: vec![],
    }
}

// ───────────────────────────── (a) contract ─────────────────────────────

#[test]
fn the_list_is_the_engines_field_by_field() {
    let mut sent = list();
    sent.categories.push(SlipRoute {
        id: 7,
        printer_id: 2,
    });
    sent.products.push(SlipRoute {
        id: 70,
        printer_id: 3,
    });
    let input: engine::SlipPrinters = contract_inp(&sent).unwrap();
    let back: SlipPrinters = contract_out(&input).unwrap();
    assert_eq!(back, sent);
}

#[test]
fn an_unknown_key_is_a_contract_error() {
    let mut value = serde_json::to_value(list()).unwrap();
    value["surprise"] = json!(1);
    assert!(serde_json::from_value::<SlipPrinters>(value).is_err());
}

// ───────────────────────────── (b) wiring ─────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn a_manager_stores_the_list_and_nobody_else() {
    let te = crate::support::open_seeded().await;
    let e = &te.engine;
    assert_eq!(
        code(&e.get_slip_printers().await.unwrap_err()),
        "not_logged_in"
    );
    e.login("75061189702".into(), Some("4444".into()))
        .await
        .unwrap();
    assert_eq!(
        code(&e.set_slip_printers(list()).await.unwrap_err()),
        "forbidden"
    );
    e.login(MANAGER_INSZ.into(), Some(MANAGER_PIN.into()))
        .await
        .unwrap();
    assert!(e.get_slip_printers().await.unwrap().printers.is_empty());
    assert_eq!(e.set_slip_printers(list()).await.unwrap(), list());
    assert_eq!(e.get_slip_printers().await.unwrap(), list());
    assert!(e.list_failed_slips().await.unwrap().is_empty());
    e.shutdown().await.unwrap();
}
