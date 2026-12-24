//! The two documents a waiter handheld (Sunmi V3H) prints itself, on 32
//! columns: `golden/handheld_*.txt` are what comes out on paper. After a
//! wanted change write them again with `UPDATE_GOLDEN=1` and read them.

use pos_fiscal::response::{FdmReference, VatCalcItem};
use pos_fiscal::ticket::{
    FiscalTicket, ReceiptLanguage, TicketLine, TicketPayment, ticket_type_label,
};
use pos_fiscal::types::{EventLabel, VatLabel};
use pos_print::escpos::PaperWidth;
use pos_print::receipt::format_receipt;
use pos_print::render::render_plain_text_for;

const SIGNATURE: &str = "a3f9c2b1e8d4750616fb92c3a4e5d6f701234567";
const URL: &str = "https://www.gs2.be/Mk9Xa7Qb2Lc4Rd8Se3Tf5Ug";

fn line(quantity: f64, description: &str, unit_price: f64, vat_code: &str) -> TicketLine {
    TicketLine {
        quantity,
        description: description.to_string(),
        unit_price,
        total: quantity * unit_price,
        vat_code: vat_code.to_string(),
        weighed: false,
    }
}

fn vat(label: VatLabel, rate: f64, net: f64, vat: f64, gross: f64) -> VatCalcItem {
    VatCalcItem {
        label,
        rate,
        taxable_amount: net,
        vat_amount: vat,
        total_amount: gross,
        out_of_scope: false,
    }
}

/// A big table, with the longest texts there are.
fn ticket(label: EventLabel) -> FiscalTicket {
    let sale = label == EventLabel::N;
    let paid = |method: &str, amount, brand: Option<&str>| TicketPayment {
        method: method.to_string(),
        amount,
        brand: brand.map(str::to_string),
    };
    FiscalTicket {
        restaurant_name: "Tokyo Sushi Bar Liège Guillemins".to_string(),
        restaurant_address: "Rue des Guillemins 125, 4000 Liège".to_string(),
        restaurant_vat: "BE0499999960".to_string(),
        restaurant_est_no: "2123456791".to_string(),
        restaurant_legal_name: "Société Exemple SRL".to_string(),
        pos_id: "CFOD0061234567".to_string(),
        pos_sw_version: "pili-pos/1.0.0".to_string(),
        terminal_id: "POS1".to_string(),
        device_id: "V3H-VB12345678901".to_string(),
        operator: "Marie Dupont".to_string(),
        pos_datetime: "2026-07-03T21:34:56+02:00".to_string(),
        ticket_number: 1587,
        event_label: label,
        is_training: false,
        lines: vec![
            line(12.0, "Menu dégustation du chef, crème brûlée", 85.0, "B"),
            line(4.0, "Saké Junmaï 75 cl", 48.5, "A"),
            line(1.0, "Thé vert", 3.9, "B"),
        ],
        subtotal: 1217.90,
        total: 1217.90,
        vat_breakdown: if sale {
            vec![
                vat(VatLabel::A, 21.0, 160.33, 33.67, 194.0),
                vat(VatLabel::B, 12.0, 914.20, 109.70, 1023.90),
            ]
        } else {
            Vec::new()
        },
        payments: if sale {
            vec![paid("Carte de crédit", 1217.90, Some("American Express"))]
        } else {
            Vec::new()
        },
        rounding: None,
        fdm_ref: Some(FdmReference {
            fdm_id: "FDM02000425".to_string(),
            fdm_date_time: "2026-07-03T21:34:57+02:00".to_string(),
            event_label: label,
            event_counter: 214,
            total_counter: 1587,
        }),
        short_signature: sale.then(|| SIGNATURE.to_string()),
        verification_url: sale.then(|| URL.to_string()),
        footer: vec!["www.systemedecaisseenregistreuse.be".to_string()],
        ticket_type_label: ticket_type_label(label, ReceiptLanguage::Fr).to_string(),
        is_refund: false,
        lang: ReceiptLanguage::Fr,
        original: None,
        copy_made_at: None,
        unpaid: false,
    }
}

fn check(name: &str, golden: &str, label: EventLabel) {
    let bytes = format_receipt(&ticket(label), PaperWidth::Handheld);
    let text = render_plain_text_for(&bytes, PaperWidth::Handheld);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden");
        std::fs::write(format!("{dir}/{name}.txt"), text).expect("write the golden file");
        return;
    }
    assert_eq!(text, golden, "{name}");
}

#[test]
fn a_provisional_bill() {
    check(
        "handheld_pre_bill",
        include_str!("golden/handheld_pre_bill.txt"),
        EventLabel::P,
    );
}

#[test]
fn a_vat_ticket() {
    check(
        "handheld_vat_ticket",
        include_str!("golden/handheld_vat_ticket.txt"),
        EventLabel::N,
    );
}

/// What a Sunmi printer needs first, and what it has no use for.
#[test]
fn the_bytes_are_for_a_sunmi_printer() {
    for label in [EventLabel::P, EventLabel::N] {
        let bytes = format_receipt(&ticket(label), PaperWidth::Handheld);
        // Reset, double-byte Chinese off, then code page CP858.
        assert!(bytes.starts_with(b"\x1b@\x1c.\x1bt\x13"));
        let has = |command: &[u8]| bytes.windows(command.len()).any(|w| w == command);
        assert!(!has(b"\x1dV"), "cut");
        assert!(!has(b"\x1bp"), "drawer");
        assert!(!has(b"\x10\x14"), "drawer, real time");
        assert!(!has(b"\x1c("), "Epson's UTF-8 mode");
    }
}

/// At most 384 dots, whatever the length of the address in the QR code.
#[test]
fn the_qr_code_fits_the_paper() {
    // Byte capacity at level M and modules per side, versions 4 to 19.
    let versions = [(62, 33), (122, 45), (251, 61), (331, 69), (624, 93)];
    for (bytes, modules) in versions {
        let mut ticket = ticket(EventLabel::N);
        ticket.verification_url = Some("x".repeat(bytes));
        let escpos = format_receipt(&ticket, PaperWidth::Handheld);
        // GS ( k, function 167: the module size.
        let set = b"\x1d(k\x03\x001C";
        let at = escpos.windows(set.len()).position(|w| w == set).unwrap();
        let size = usize::from(escpos[at + set.len()]);
        assert!(size >= 4 && size * modules <= 384, "{bytes} bytes: {size}");
    }
}
