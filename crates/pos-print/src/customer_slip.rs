//! Customer slip formatter for `HubRise` webshop orders.
//!
//! Non-fiscal counterpart to `receipt.rs`. Used by the POS to print
//! the slip handed to the driver / pickup customer. Always carries
//! the legal "not a valid VAT ticket" mention: the slip is not the fiscal
//! ticket, which is the receipt printed by `receipt.rs` when the
//! order is signed by the FDM.

use pos_fiscal::ticket::{ReceiptLanguage, invalid_disclaimer};

use crate::escpos::{Alignment, EscPosBuilder, PaperWidth, TextStyle};
use crate::receipt::item_line;

#[derive(Debug, Clone)]
pub struct CustomerLine {
    pub quantity: i64,
    /// The signed name, with its options: "California roll (sans Avocat)".
    pub product_name: String,
    /// Total for this line in eurocents.
    pub line_total_cents: i64,
}

#[derive(Debug, Clone, Default)]
pub struct CustomerInfo {
    pub name: Option<String>,
    pub phone: Option<String>,
    /// The code to give when calling a platform's support.
    pub phone_access_code: Option<String>,
    /// The number is the platform's support, not the customer's.
    pub phone_is_support: bool,
    pub address_1: Option<String>,
    pub address_2: Option<String>,
    pub postal_code: Option<String>,
    pub city: Option<String>,
    /// Door code, how to find the place.
    pub delivery_notes: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CustomerSlip {
    pub restaurant_name: String,
    pub restaurant_address: String,
    /// "2026-04-11 12:30" - already formatted by the caller.
    pub printed_at: String,
    pub source: String,
    pub service_type: String,
    pub short_ref: String,
    pub lines: Vec<CustomerLine>,
    pub total_cents: i64,
    /// What goes in the bag with the food: chopsticks, sauce.
    pub extras: Vec<String>,
    /// What a cash customer pays with, and the change to take along.
    pub cash: Option<(i64, i64)>,
    pub customer: CustomerInfo,
    /// The page a platform gives the restaurant's own driver to track
    /// the delivery; printed as a QR code.
    pub driver_pickup_url: Option<String>,
    /// The language of the tickets: that of the legal mention.
    pub lang: ReceiptLanguage,
}

/// Build the ESC/POS byte stream for a customer slip.
pub fn format_customer_slip(slip: &CustomerSlip, paper: PaperWidth) -> Vec<u8> {
    let mut p = EscPosBuilder::for_paper(paper);

    // ── Restaurant header ────────────────────────────────────────
    p.align(Alignment::Center);
    p.style(TextStyle {
        bold: true,
        double_height: true,
        ..Default::default()
    });
    p.textln(&slip.restaurant_name);
    p.style_reset();
    p.textln(&slip.restaurant_address);
    p.separator('-');

    // ── Order metadata ───────────────────────────────────────────
    p.align(Alignment::Left);
    p.text_columns("Date:", &slip.printed_at);
    p.text_columns("Canal:", &slip.source);
    p.text_columns("Type:", &slip.service_type);
    p.text_columns("Ref:", &slip.short_ref);
    p.separator('-');

    // ── Line items ───────────────────────────────────────────────
    for line in &slip.lines {
        let qty_desc = format!("{}x {}", line.quantity, line.product_name);
        item_line(&mut p, &qty_desc, &format_eur(line.line_total_cents));
    }
    p.separator('-');

    // ── Total ────────────────────────────────────────────────────
    p.style(TextStyle {
        bold: true,
        double_height: true,
        ..Default::default()
    });
    p.text_columns("TOTAL", &format_eur(slip.total_cents));
    p.style_reset();
    cash_and_extras(&mut p, slip);

    // ── Customer block ───────────────────────────────────────────
    let c = &slip.customer;
    let has_customer = c.name.is_some()
        || c.phone.is_some()
        || c.phone_access_code.is_some()
        || c.address_1.is_some()
        || c.address_2.is_some()
        || c.postal_code.is_some()
        || c.city.is_some()
        || c.delivery_notes.is_some();
    if has_customer {
        p.align(Alignment::Left);
        if let Some(name) = &c.name {
            p.style(TextStyle {
                bold: true,
                ..Default::default()
            });
            p.textln(name);
            p.style_reset();
        }
        phone_lines(&mut p, c, &slip.source);
        if let Some(addr) = &c.address_1 {
            p.textln(addr);
        }
        if let Some(addr) = &c.address_2 {
            p.textln(addr);
        }
        let city_line = match (&c.postal_code, &c.city) {
            (Some(pc), Some(city)) => Some(format!("{pc} {city}")),
            (Some(pc), None) => Some(pc.clone()),
            (None, Some(city)) => Some(city.clone()),
            (None, None) => None,
        };
        if let Some(line) = city_line {
            p.textln(&line);
        }
        if let Some(notes) = &c.delivery_notes {
            p.style(TextStyle {
                bold: true,
                ..Default::default()
            });
            p.textln_wrapped(notes);
            p.style_reset();
        }
        p.separator('-');
    }

    // ── Driver tracking page ─────────────────────────────────────
    if let Some(url) = slip
        .driver_pickup_url
        .as_deref()
        .filter(|u| !u.trim().is_empty())
    {
        p.align(Alignment::Center);
        p.textln("Livreur: scanner ce code");
        p.qr_code(url, 6);
        p.feed(1);
        p.separator('-');
    }

    // ── Non-fiscal disclaimer (always) ───────────────────────────
    p.align(Alignment::Center);
    p.style(TextStyle {
        bold: true,
        ..Default::default()
    });
    p.textln_wrapped(invalid_disclaimer(slip.lang));
    p.style_reset();

    // ── End ──────────────────────────────────────────────────────
    p.feed(4);
    p.cut();
    p.build()
}

/// The change to take along, then what goes in the bag with the food.
fn cash_and_extras(p: &mut EscPosBuilder, slip: &CustomerSlip) {
    if let Some((tendered, change)) = slip.cash {
        p.style(TextStyle {
            bold: true,
            ..Default::default()
        });
        p.text_columns("Le client paie avec", &format_eur(tendered));
        p.text_columns("A rendre", &format_eur(change));
        p.style_reset();
    }
    p.separator('-');
    if !slip.extras.is_empty() {
        p.textln("Extras");
        for extra in &slip.extras {
            p.textln_wrapped(&format!("  + {extra}"));
        }
        p.separator('-');
    }
}

/// The customer's number, or the platform's support and the code to give
/// when calling it.
fn phone_lines(p: &mut EscPosBuilder, c: &CustomerInfo, source: &str) {
    if let Some(phone) = &c.phone {
        if c.phone_is_support {
            p.textln_wrapped(&format!("Support {source}: {phone}"));
        } else {
            p.textln(phone);
        }
    }
    if let Some(code) = &c.phone_access_code {
        p.textln_wrapped(&format!("Code a donner au support: {code}"));
    }
}

/// Format an integer cents amount as `"12.50"` (no currency symbol;
/// the slip layout already implies EUR).
fn format_eur(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sample() -> CustomerSlip {
        CustomerSlip {
            restaurant_name: "Tokyo Sushi Bar".to_string(),
            restaurant_address: "Rue Test 1, 1000 Bruxelles".to_string(),
            printed_at: "2026-04-11 12:30".to_string(),
            source: "Deliveroo".to_string(),
            service_type: "Livraison".to_string(),
            short_ref: "abcd1234".to_string(),
            lines: vec![
                CustomerLine {
                    quantity: 2,
                    product_name: "Maki saumon x8".to_string(),
                    line_total_cents: 2400,
                },
                CustomerLine {
                    quantity: 1,
                    product_name: "Ice Tea 33cl".to_string(),
                    line_total_cents: 300,
                },
            ],
            total_cents: 2700,
            extras: vec!["Baguettes (2)".to_string()],
            cash: Some((5000, 2300)),
            driver_pickup_url: None,
            lang: ReceiptLanguage::Fr,
            customer: CustomerInfo {
                name: Some("Alice Martin".to_string()),
                phone: Some("+32475111111".to_string()),
                phone_access_code: None,
                phone_is_support: false,
                address_1: Some("Rue Leopold 12".to_string()),
                address_2: None,
                postal_code: Some("4000".to_string()),
                city: Some("Liege".to_string()),
                delivery_notes: None,
            },
        }
    }

    #[test]
    fn fits_58_mm_paper() {
        crate::render::assert_58_mm_prints_the_80_mm_words(|paper| {
            format_customer_slip(&sample(), paper)
        });
    }

    fn contains(bytes: &[u8], text: &[u8]) -> bool {
        bytes.windows(text.len()).any(|w| w == text)
    }

    #[test]
    fn a_delivery_carries_the_door_instructions() {
        let mut slip = sample();
        slip.customer.address_2 = Some("Boite 3".to_string());
        slip.customer.delivery_notes = Some("Digicode 1234. Sonner fort".to_string());
        let bytes = format_customer_slip(&slip, PaperWidth::Mm80);
        assert!(contains(&bytes, b"Boite 3"));
        assert!(contains(&bytes, b"Digicode 1234. Sonner fort"));
    }

    fn text_of(slip: &CustomerSlip) -> String {
        crate::render::render_plain_text(&format_customer_slip(slip, PaperWidth::Mm80))
    }

    #[test]
    fn the_support_of_a_platform_is_not_taken_for_the_customer() {
        let mut slip = sample();
        assert!(text_of(&slip).lines().any(|l| l.trim() == "+32475111111"));
        slip.customer.phone_is_support = true;
        slip.customer.phone_access_code = Some("123 45".to_string());
        let text = text_of(&slip);
        assert!(text.contains("Support Deliveroo: +32475111111"), "{text}");
        assert!(text.contains("Code a donner au support: 123 45"), "{text}");
    }

    #[test]
    fn the_extras_and_the_change_have_their_own_lines() {
        let mut slip = sample();
        let text = text_of(&slip);
        let row = |name: &str| {
            text.lines()
                .find(|l| l.starts_with(name))
                .unwrap_or_else(|| panic!("{name}: {text}"))
        };
        assert!(row("Le client paie avec").ends_with("50.00"));
        assert!(row("A rendre").ends_with("23.00"));
        assert!(text.contains("+ Baguettes (2)"));
        slip.cash = None;
        slip.extras.clear();
        let text = text_of(&slip);
        assert!(!text.contains("A rendre") && !text.contains("Extras"));
    }

    #[test]
    fn the_driver_page_is_a_qr_code_only_when_the_platform_gives_one() {
        let url = b"https://uber.example/track/abc";
        let without = format_customer_slip(&sample(), PaperWidth::Mm80);
        assert!(!contains(&without, b"Livreur"));
        let mut slip = sample();
        slip.driver_pickup_url = Some("https://uber.example/track/abc".to_string());
        let with = format_customer_slip(&slip, PaperWidth::Mm80);
        assert!(contains(&with, b"Livreur"));
        assert!(contains(&with, url));
    }

    #[test]
    fn contains_restaurant_header() {
        let bytes = format_customer_slip(&sample(), PaperWidth::Mm80);
        assert!(bytes.windows(15).any(|w| w == b"Tokyo Sushi Bar"));
    }

    #[test]
    fn contains_total_value() {
        let bytes = format_customer_slip(&sample(), PaperWidth::Mm80);
        // 2700 cents → "27.00"
        assert!(bytes.windows(5).any(|w| w == b"27.00"));
    }

    #[test]
    fn contains_disclaimer() {
        let bytes = format_customer_slip(&sample(), PaperWidth::Mm80);
        let text = crate::render::one_line(&crate::render::render_plain_text(&bytes));
        assert!(
            text.contains("CECI N'EST PAS UN TICKET DE CAISSE T.V.A. VALABLE"),
            "{text}"
        );
    }

    #[test]
    fn contains_customer_name() {
        let bytes = format_customer_slip(&sample(), PaperWidth::Mm80);
        assert!(bytes.windows(12).any(|w| w == b"Alice Martin"));
    }

    #[test]
    fn ends_with_cut() {
        let bytes = format_customer_slip(&sample(), PaperWidth::Mm80);
        assert!(bytes.windows(4).any(|w| w == [0x1D, b'V', 66, 3]));
    }

    #[test]
    fn format_eur_cents() {
        assert_eq!(format_eur(0), "0.00");
        assert_eq!(format_eur(50), "0.50");
        assert_eq!(format_eur(2400), "24.00");
        assert_eq!(format_eur(2705), "27.05");
    }

    #[test]
    fn format_eur_negative_cents() {
        // A refund/adjustment slip could carry a negative total.
        assert_eq!(format_eur(-500), "-5.00");
        // Under one euro the sign has no digit to stand on.
        assert_eq!(format_eur(-25), "-0.25");
    }

    #[test]
    fn a_long_line_keeps_its_options_whole() {
        let mut slip = sample();
        slip.lines = vec![CustomerLine {
            quantity: 2,
            product_name: "California roll (Soja, sans Avocat, 2x Cheese, sans Sesame)".into(),
            line_total_cents: 2100,
        }];
        for paper in [PaperWidth::Mm80, PaperWidth::Mm58] {
            let text =
                crate::render::render_plain_text_for(&format_customer_slip(&slip, paper), paper);
            let words = crate::render::one_line(&text);
            assert!(
                words.contains("2x California roll (Soja, sans Avocat, 2x Cheese, sans Sesame)"),
                "{text}"
            );
            assert!(words.contains("21.00"), "{text}");
        }
    }

    #[test]
    fn slip_omits_the_customer_block_when_no_customer_data_is_present() {
        let mut slip = sample();
        slip.customer = CustomerInfo::default();
        let text = crate::render::render_plain_text(&format_customer_slip(&slip, PaperWidth::Mm80));
        assert!(!text.contains("Alice Martin"));
    }

    #[test]
    fn slip_rows_never_exceed_paper_width_with_a_very_long_product_name() {
        let mut slip = sample();
        slip.lines.push(CustomerLine {
            quantity: 99,
            product_name: "X".repeat(120),
            line_total_cents: 999_999_999,
        });
        let text = crate::render::render_plain_text(&format_customer_slip(&slip, PaperWidth::Mm80));
        for line in text.lines() {
            assert!(
                line.chars().count() <= 48,
                "line exceeds 48 columns ({} chars): {line:?}",
                line.chars().count()
            );
        }
    }

    #[test]
    fn cjk_product_names_degrade_to_question_marks_not_panic() {
        // Non-fiscal document, same CP858 constraint as the fiscal
        // receipt (see escpos::encode_cp858) - documented, not a bug.
        let mut slip = sample();
        slip.lines.push(CustomerLine {
            quantity: 1,
            product_name: "寿司".to_string(),
            line_total_cents: 500,
        });
        let text = crate::render::render_plain_text(&format_customer_slip(&slip, PaperWidth::Mm80));
        assert!(
            text.contains("??"),
            "CJK chars must degrade to '?':\n{text}"
        );
    }
}
