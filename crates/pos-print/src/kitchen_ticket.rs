//! Kitchen ticket formatter for `HubRise` webshop orders.
//!
//! Layout is **non-fiscal** - no VAT breakdown, no FDM signature,
//! no QR code. The cook only needs items, options, and notes; the
//! legal "not a valid VAT ticket" mention closes it.
//! Built on top of the same `EscPosBuilder` used by `receipt.rs` so
//! the binary command pipeline stays uniform.

use pos_fiscal::ticket::{ReceiptLanguage, invalid_disclaimer};

use crate::escpos::{Alignment, PaperWidth, TextStyle};
use crate::slip_text::{self, ItemZh, SlipLanguage, pair};

/// An option of an online order's item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KitchenOption {
    /// The plain name, without "sans" when `removed`.
    pub name: String,
    /// Its Chinese, when the menu has it.
    pub name_zh: Option<String>,
    pub quantity: i64,
    /// The customer does not want it: prints as "SANS ...", in bold.
    pub removed: bool,
}

impl KitchenOption {
    /// "Riz", "2x Riz", "SANS Riz", in the language of the printer. The word
    /// is in that language even when the menu has no Chinese for the option.
    fn label(&self, language: SlipLanguage) -> String {
        if self.removed {
            let ticket = format!("SANS {}", self.name);
            return match (language, &self.name_zh) {
                (SlipLanguage::Ticket, _) => ticket,
                (SlipLanguage::Chinese, Some(zh)) => format!("不要{zh}"),
                (SlipLanguage::Chinese, None) => format!("不要 {}", self.name),
                (SlipLanguage::Both, Some(zh)) => format!("不要{zh} / {ticket}"),
                (SlipLanguage::Both, None) => format!("不要 {ticket}"),
            };
        }
        let name = pair(language, &self.name, self.name_zh.as_deref(), " / ");
        if self.quantity > 1 {
            format!("{}x {name}", self.quantity)
        } else {
            name
        }
    }
}

/// Owned, formatter-friendly view of a `HubRise` order line. The
/// caller (the Tauri command layer) parses the raw `HubRise` JSON and
/// hands us only what we need to print, so this crate stays free of
/// any `HubRise` type dependency.
#[derive(Debug, Clone)]
pub struct KitchenItem {
    pub quantity: i64,
    pub product_name: String,
    pub options: Vec<KitchenOption>,
    /// Per-item customer comment, if any.
    pub notes: Option<String>,
    /// The product in Chinese; the customer's comment prints as typed.
    pub zh: ItemZh,
}

#[derive(Debug, Clone)]
pub struct KitchenTicket {
    /// `HubRise` channel ("Deliveroo", "Uber Eats", "Web", …).
    pub source: String,
    /// Pre-formatted service-type label ("Livraison", "À emporter", …).
    pub service_type: String,
    /// Short id displayed on the slip - typically the first 8 chars
    /// of the `HubRise` order id.
    pub short_ref: String,
    /// Optional ready-at clock string ("12:45") to print at the top.
    pub ready_at: Option<String>,
    pub items: Vec<KitchenItem>,
    /// Order-level note from the customer (delivery instructions,
    /// allergies, …).
    pub order_notes: Option<String>,
    /// What to put in the bag with the food (chopsticks, sauce), in French
    /// and in Chinese.
    pub extras: Vec<(String, String)>,
    /// The language of the tickets: that of the legal mention.
    pub lang: ReceiptLanguage,
    /// The language of the printer.
    pub language: SlipLanguage,
}

/// Build the ESC/POS byte stream for a kitchen ticket. The output
/// is ready to send to a `TcpPrinter`.
pub fn format_kitchen_ticket(ticket: &KitchenTicket, paper: PaperWidth) -> Vec<u8> {
    let mut p = slip_text::builder(ticket.language, paper);
    let l = |fr: &str, zh: &str| pair(ticket.language, fr, Some(zh), " ");

    // ── Header ────────────────────────────────────────────────────
    p.align(Alignment::Center);
    p.style(TextStyle {
        bold: true,
        double_height: true,
        double_width: true,
        ..Default::default()
    });
    p.textln(&l("CUISINE", "厨房"));
    p.style_reset();
    p.separator('=');

    p.align(Alignment::Center);
    p.style(TextStyle {
        bold: true,
        ..Default::default()
    });
    p.textln(&format!("{}  |  {}", ticket.source, ticket.service_type));
    p.style_reset();
    p.textln_wrapped(&format!("Ref: {}", ticket.short_ref));
    if let Some(ready) = &ticket.ready_at {
        p.style(TextStyle {
            bold: true,
            ..Default::default()
        });
        p.textln_wrapped(&format!("{} {ready}", l("Pret a:", "取餐时间")));
        p.style_reset();
    }

    p.separator('-');

    // ── Items ─────────────────────────────────────────────────────
    p.align(Alignment::Left);
    for item in &ticket.items {
        // Main line: " 2x  Maki saumon x8"
        if ticket.language == SlipLanguage::Ticket {
            p.style(TextStyle {
                bold: true,
                ..Default::default()
            });
            p.textln(&format!(" {}x {}", item.quantity, item.product_name));
            p.style_reset();
        } else {
            slip_text::product(
                &mut p,
                ticket.language,
                &format!("{} x ", item.quantity),
                &item.product_name,
                item.zh.name.as_deref(),
            );
        }

        // Options indented with a chevron
        for option in &item.options {
            let line = format!("    > {}", option.label(ticket.language));
            if option.removed {
                p.style(TextStyle {
                    bold: true,
                    ..Default::default()
                });
                p.textln(&line);
                p.style_reset();
            } else {
                p.textln(&line);
            }
        }

        // Per-item customer note in quotes
        if let Some(note) = &item.notes {
            p.textln(&format!("    \"{note}\""));
        }
    }

    // ── Extras ───────────────────────────────────────────────────
    if !ticket.extras.is_empty() {
        p.separator('-');
        p.align(Alignment::Left);
        p.style(TextStyle {
            bold: true,
            ..Default::default()
        });
        p.textln(&l("EXTRAS", "附加"));
        p.style_reset();
        for (fr, zh) in &ticket.extras {
            p.textln_wrapped(&format!(
                "  + {}",
                pair(ticket.language, fr, Some(zh), " / ")
            ));
        }
    }

    // ── Order-level notes ────────────────────────────────────────
    if let Some(note) = &ticket.order_notes {
        p.separator('-');
        p.align(Alignment::Center);
        p.style(TextStyle {
            bold: true,
            ..Default::default()
        });
        p.textln_wrapped(&format!("\"{note}\""));
        p.style_reset();
    }

    // ── Not a VAT ticket ─────────────────────────────────────────
    p.separator('-');
    p.align(Alignment::Center);
    p.textln_wrapped(invalid_disclaimer(ticket.lang));

    // ── End ──────────────────────────────────────────────────────
    p.feed(4);
    p.cut();
    p.build()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn option(name: &str) -> KitchenOption {
        KitchenOption {
            name: name.to_string(),
            name_zh: None,
            quantity: 1,
            removed: false,
        }
    }

    /// The option lines of a slip whose item has `options`.
    fn option_lines(language: SlipLanguage, options: Vec<KitchenOption>) -> Vec<String> {
        let mut ticket = sample();
        ticket.language = language;
        ticket.items.truncate(1);
        ticket.items[0].options = options;
        crate::render::render_plain_text(&format_kitchen_ticket(&ticket, PaperWidth::Mm80))
            .lines()
            .filter_map(|line| line.trim().strip_prefix("> ").map(str::to_string))
            .collect()
    }

    #[test]
    fn a_removed_option_says_so_in_the_language_of_the_printer() {
        let options = || {
            vec![
                KitchenOption {
                    name_zh: Some("芥末".into()),
                    removed: true,
                    ..option("Wasabi")
                },
                KitchenOption {
                    removed: true,
                    quantity: 2,
                    ..option("Gingembre")
                },
            ]
        };
        for (language, expected) in [
            (SlipLanguage::Ticket, ["SANS Wasabi", "SANS Gingembre"]),
            (SlipLanguage::Chinese, ["不要芥末", "不要 Gingembre"]),
            (
                SlipLanguage::Both,
                ["不要芥末 / SANS Wasabi", "不要 SANS Gingembre"],
            ),
        ] {
            assert_eq!(option_lines(language, options()), expected);
        }
    }

    #[test]
    fn an_option_taken_twice_says_so() {
        let options = || {
            vec![KitchenOption {
                name_zh: Some("米饭".into()),
                quantity: 2,
                ..option("Riz")
            }]
        };
        for (language, expected) in [
            (SlipLanguage::Ticket, "2x Riz"),
            (SlipLanguage::Chinese, "2x 米饭"),
            (SlipLanguage::Both, "2x 米饭 / Riz"),
        ] {
            assert_eq!(option_lines(language, options()), [expected]);
        }
    }

    #[test]
    fn a_removed_option_prints_on_58_mm_too() {
        let mut ticket = sample();
        ticket.items[0].options = vec![KitchenOption {
            removed: true,
            ..option("Wasabi")
        }];
        crate::render::assert_58_mm_prints_the_80_mm_words(|paper| {
            format_kitchen_ticket(&ticket, paper)
        });
    }

    pub(crate) fn sample() -> KitchenTicket {
        KitchenTicket {
            source: "Deliveroo".to_string(),
            service_type: "Livraison".to_string(),
            short_ref: "abcd1234".to_string(),
            ready_at: Some("12:45".to_string()),
            items: vec![
                KitchenItem {
                    quantity: 2,
                    product_name: "Maki saumon x8".to_string(),
                    options: vec![option("Sauce soja sucree")],
                    notes: Some("sans gingembre".to_string()),
                    zh: ItemZh::default(),
                },
                KitchenItem {
                    quantity: 1,
                    product_name: "California Roll x8".to_string(),
                    options: vec![],
                    notes: None,
                    zh: ItemZh::default(),
                },
            ],
            order_notes: Some("Sonner a l'etage".to_string()),
            extras: vec![("Baguettes (2)".into(), "筷子 (2)".into())],
            lang: ReceiptLanguage::Fr,
            language: SlipLanguage::default(),
        }
    }

    #[test]
    fn fits_58_mm_paper() {
        crate::render::assert_58_mm_prints_the_80_mm_words(|paper| {
            format_kitchen_ticket(&sample(), paper)
        });
    }

    #[test]
    fn the_extras_print_in_the_language_of_the_printer() {
        for (language, title, line) in [
            (SlipLanguage::Ticket, "EXTRAS", "+ Baguettes (2)"),
            (SlipLanguage::Chinese, "附加", "+ 筷子 (2)"),
            (
                SlipLanguage::Both,
                "附加 EXTRAS",
                "+ 筷子 (2) / Baguettes (2)",
            ),
        ] {
            let mut ticket = sample();
            ticket.language = language;
            let text = |t: &KitchenTicket| {
                crate::render::render_plain_text(&format_kitchen_ticket(t, PaperWidth::Mm80))
            };
            let with = text(&ticket);
            assert!(with.lines().any(|l| l.trim() == title), "{with}");
            assert!(with.lines().any(|l| l.trim() == line), "{with}");
            ticket.extras.clear();
            assert!(!text(&ticket).contains(title));
        }
    }

    #[test]
    fn contains_cuisine_header() {
        let bytes = format_kitchen_ticket(&sample(), PaperWidth::Mm80);
        assert!(bytes.windows(7).any(|w| w == b"CUISINE"));
    }

    #[test]
    fn contains_channel_and_service_type() {
        let bytes = format_kitchen_ticket(&sample(), PaperWidth::Mm80);
        assert!(bytes.windows(9).any(|w| w == b"Deliveroo"));
        assert!(bytes.windows(9).any(|w| w == b"Livraison"));
    }

    #[test]
    fn contains_items_with_quantity() {
        let bytes = format_kitchen_ticket(&sample(), PaperWidth::Mm80);
        assert!(bytes.windows(14).any(|w| w == b"Maki saumon x8"));
        assert!(bytes.windows(2).any(|w| w == b"2x"));
    }

    #[test]
    fn contains_options_and_notes() {
        let bytes = format_kitchen_ticket(&sample(), PaperWidth::Mm80);
        assert!(bytes.windows(17).any(|w| w == b"Sauce soja sucree"));
        assert!(bytes.windows(14).any(|w| w == b"sans gingembre"));
    }

    #[test]
    fn ends_with_cut() {
        let bytes = format_kitchen_ticket(&sample(), PaperWidth::Mm80);
        // GS V 66 3 - partial cut
        assert!(bytes.windows(4).any(|w| w == [0x1D, b'V', 66, 3]));
    }

    #[test]
    fn contains_order_level_notes() {
        let bytes = format_kitchen_ticket(&sample(), PaperWidth::Mm80);
        assert!(bytes.windows(15).any(|w| w == b"Sonner a l'etag"));
    }

    #[test]
    fn omits_ready_at_and_order_notes_blocks_when_absent() {
        let mut ticket = sample();
        ticket.ready_at = None;
        ticket.order_notes = None;
        let text =
            crate::render::render_plain_text(&format_kitchen_ticket(&ticket, PaperWidth::Mm80));
        assert!(!text.contains("Pret a:"));
    }

    #[test]
    fn cjk_product_names_and_options_degrade_to_question_marks_not_panic() {
        let mut ticket = sample();
        ticket.items.push(KitchenItem {
            quantity: 1,
            product_name: "寿司盛り合わせ".to_string(),
            options: vec![option("わさび抜き")],
            notes: None,
            zh: ItemZh::default(),
        });
        let text =
            crate::render::render_plain_text(&format_kitchen_ticket(&ticket, PaperWidth::Mm80));
        assert!(text.contains('?'), "CJK chars must degrade to '?':\n{text}");
    }
}
