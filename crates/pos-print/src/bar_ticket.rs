//! Bar / kitchen order slip for table orders and direct sales.
//!
//! Layout of the SPF's example bar ticket (2026-09-24): date, operator,
//! table, then "quantity x article" lines. A bar ticket never shows a
//! price and carries the "not a VAT ticket" mention. The webshop's
//! kitchen slip (`kitchen_ticket.rs`) is a different, non-certified
//! layout.

use pos_fiscal::ticket::{ReceiptLanguage, invalid_disclaimer};

use crate::escpos::{Alignment, EscPosBuilder, PaperWidth, TextStyle};
use crate::labels::BarLabels;
use crate::slip_text::{self, ItemZh, SlipLanguage, pair, word};

/// One line sent to the bar or kitchen: what was just ordered, or a
/// correction (negative quantity).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarItem {
    pub quantity: i32,
    pub name: String,
    /// The line's note for the kitchen ("sans wasabi"), printed under
    /// the item. Never an amount, never part of a fiscal record.
    pub note: Option<String>,
    /// What goes with the item, printed under it: the options picked with a
    /// weighed bowl ("Bouillon tomate", "Piquant moyen"). Never an amount.
    pub options: Vec<String>,
    /// The same in Chinese, for a printer that prints it.
    pub zh: ItemZh,
}

/// The number of the day of a takeaway and the name of its customer
/// (local data, UX audit T2). Printed in large type in place of "Vente
/// directe"; never an amount, never part of a fiscal record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeawayMark {
    /// `E-61`.
    pub label: String,
    /// The customer name, when one was entered.
    pub name: Option<String>,
    /// Set for a takeaway paid on collection: the slip says "À emporter" in
    /// place of "Vente directe", with the time when it is known.
    pub pickup: Option<Pickup>,
}

/// A takeaway the customer pays when collecting it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pickup {
    /// `19:00`, when the operator typed it.
    pub time: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BarTicket {
    /// Local date and time of the order, already formatted
    /// ("15/06/2026 12:09:35").
    pub date_time: String,
    /// Name of the operator who sent the order.
    pub operator: String,
    /// Table number; `None` for a direct sale.
    pub table: Option<i32>,
    /// The zone letters of the table ("A"): the slip then writes "Table A-19".
    /// Display only, the table is its number.
    pub table_zone: Option<String>,
    /// The number and the customer of a numbered takeaway (a direct sale).
    pub takeaway: Option<TakeawayMark>,
    pub items: Vec<BarItem>,
    pub lang: ReceiptLanguage,
    /// The language of the printer.
    pub language: SlipLanguage,
    pub is_training: bool,
}

/// ESC/POS bytes of the slip, ready for a `TcpPrinter`.
pub fn format_bar_ticket(ticket: &BarTicket, paper: PaperWidth) -> Vec<u8> {
    let l = |of: fn(&BarLabels) -> &'static str| word(ticket.language, ticket.lang, of);
    let mut p = slip_text::builder(ticket.language, paper);

    p.align(Alignment::Center);
    if ticket.is_training {
        p.style(TextStyle {
            bold: true,
            ..Default::default()
        });
        p.textln("TRAINING");
        p.style_reset();
    }
    p.style(TextStyle {
        bold: true,
        double_height: true,
        ..Default::default()
    });
    p.textln(&l(|l| l.title));
    p.style_reset();
    p.separator('=');

    p.align(Alignment::Left);
    p.text_columns(&l(|l| l.date), &ticket.date_time);
    p.text_columns(&l(|l| l.operator), &ticket.operator);
    let pickup = ticket.takeaway.as_ref().is_some_and(|m| m.pickup.is_some());
    let table = match ticket.table {
        Some(t) => table_text(&l(|l| l.table), ticket.table_zone.as_deref(), t),
        None if pickup => l(|l| l.takeaway),
        None => l(|l| l.direct_sale),
    };
    p.style(TextStyle {
        bold: true,
        double_height: true,
        ..Default::default()
    });
    p.textln(&table);
    p.style_reset();
    if let (Some(mark), None) = (&ticket.takeaway, ticket.table) {
        takeaway_block(&mut p, mark, &l(|l| l.pickup));
    }
    p.separator('-');

    p.textln(&l(|l| l.items_header));
    for item in &ticket.items {
        slip_text::product(
            &mut p,
            ticket.language,
            &format!("{} x ", item.quantity),
            &item.name,
            item.zh.name.as_deref(),
        );
        for (i, option) in item.options.iter().enumerate() {
            let zh = item.zh.options.get(i).and_then(Option::as_deref);
            indented_note(&mut p, "   + ", &pair(ticket.language, option, zh, " / "));
        }
        if let Some(note) = &item.note {
            let zh = item.zh.note.as_deref();
            indented_note(&mut p, "   > ", &pair(ticket.language, note, zh, " / "));
        }
    }
    p.separator('-');

    p.align(Alignment::Center);
    p.textln_wrapped(invalid_disclaimer(ticket.lang));
    p.feed(4);
    p.cut();
    p.build()
}

/// The heading put before a slip that is printed again: the first one may
/// still come out of a printer that was out of paper. No cut, the slip
/// follows.
pub fn reprint_heading(
    lang: ReceiptLanguage,
    language: SlipLanguage,
    paper: PaperWidth,
) -> Vec<u8> {
    let mut p = slip_text::builder(language, paper);
    p.align(Alignment::Center);
    p.style(TextStyle {
        bold: true,
        double_height: true,
        ..Default::default()
    });
    p.textln(&word(language, lang, |l| l.reprint));
    p.style_reset();
    p.build()
}

/// The number of a takeaway, under the "direct sale" line: the number in the
/// largest type the printer has, then the customer name in double height and
/// the time of a takeaway paid on collection.
fn takeaway_block(p: &mut EscPosBuilder, mark: &TakeawayMark, pickup_word: &str) {
    p.align(Alignment::Center);
    p.style(TextStyle {
        bold: true,
        double_height: true,
        double_width: true,
        ..Default::default()
    });
    p.textln(&mark.label);
    if let Some(name) = &mark.name {
        p.style(TextStyle {
            bold: true,
            double_height: true,
            ..Default::default()
        });
        p.textln_wrapped(name);
    }
    if let Some(time) = mark.pickup.as_ref().and_then(|p| p.time.as_deref()) {
        p.style(TextStyle {
            bold: true,
            double_height: true,
            double_width: true,
            ..Default::default()
        });
        p.textln_wrapped(&format!("{pickup_word} {time}"));
    }
    p.style_reset();
    p.align(Alignment::Left);
}

/// Print `note` after `prefix` on the first line, wrapped lines
/// aligned under it.
fn indented_note(p: &mut EscPosBuilder, prefix: &str, note: &str) {
    let indent = p.columns(prefix);
    let width = usize::from(p.chars_per_line()).saturating_sub(indent);
    let pad = " ".repeat(indent);
    for (i, line) in p.wrap(note, width.max(1)).iter().enumerate() {
        let lead = if i == 0 { prefix } else { pad.as_str() };
        p.textln(&format!("{lead}{line}"));
    }
}

/// "Table 19", or "Table A-19" for a table in a zone.
fn table_text(word: &str, zone: Option<&str>, number: i32) -> String {
    match zone {
        Some(z) => format!("{word} {z}-{number}"),
        None => format!("{word} {number}"),
    }
}

/// The notice that an order moved to another table: kitchen and bar
/// know where the dishes go. Not an order (no item, nothing to
/// prepare), not a VAT ticket (no amount, the usual mention).
#[derive(Debug, Clone)]
pub struct TransferSlip {
    /// Local date and time, already formatted.
    pub date_time: String,
    pub operator: String,
    pub from_table: i32,
    pub to_table: i32,
    /// The zone letters of each table ("A"), display only.
    pub from_zone: Option<String>,
    pub to_zone: Option<String>,
    pub lang: ReceiptLanguage,
    /// The language of the printer.
    pub language: SlipLanguage,
    pub is_training: bool,
}

/// ESC/POS bytes of the transfer notice.
pub fn format_transfer_slip(slip: &TransferSlip, paper: PaperWidth) -> Vec<u8> {
    let l = |of: fn(&BarLabels) -> &'static str| word(slip.language, slip.lang, of);
    let mut p = slip_text::builder(slip.language, paper);

    p.align(Alignment::Center);
    if slip.is_training {
        p.style(TextStyle {
            bold: true,
            ..Default::default()
        });
        p.textln("TRAINING");
        p.style_reset();
    }
    p.style(TextStyle {
        bold: true,
        double_height: true,
        ..Default::default()
    });
    p.textln(&l(|l| l.transfer_title));
    p.style_reset();
    p.separator('=');

    p.align(Alignment::Left);
    p.text_columns(&l(|l| l.date), &slip.date_time);
    p.text_columns(&l(|l| l.operator), &slip.operator);
    p.style(TextStyle {
        bold: true,
        double_height: true,
        ..Default::default()
    });
    p.textln_wrapped(&format!(
        "{} -> {}",
        table_text(&l(|l| l.table), slip.from_zone.as_deref(), slip.from_table),
        table_text(&l(|l| l.table), slip.to_zone.as_deref(), slip.to_table)
    ));
    p.style_reset();
    p.separator('-');

    p.align(Alignment::Center);
    p.textln_wrapped(invalid_disclaimer(slip.lang));
    p.feed(4);
    p.cut();
    p.build()
}

/// A kitchen note written, changed or removed after its line went to
/// the kitchen. Not an order (no quantity, nothing new to prepare), not
/// a VAT ticket (no amount, the usual mention).
#[derive(Debug, Clone)]
pub struct NoteSlip {
    /// Local date and time, already formatted.
    pub date_time: String,
    pub operator: String,
    /// Table number; `None` for a direct sale.
    pub table: Option<i32>,
    /// The zone letters of the table ("A"): the slip then writes "Table A-19".
    /// Display only, the table is its number.
    pub table_zone: Option<String>,
    /// The number and the customer of a numbered takeaway (a direct sale).
    pub takeaway: Option<TakeawayMark>,
    pub product_name: String,
    /// The new note; `None` when it was removed.
    pub note: Option<String>,
    /// The product and its note in Chinese.
    pub zh: ItemZh,
    pub lang: ReceiptLanguage,
    /// The language of the printer.
    pub language: SlipLanguage,
    pub is_training: bool,
}

/// ESC/POS bytes of the note change slip.
pub fn format_note_slip(slip: &NoteSlip, paper: PaperWidth) -> Vec<u8> {
    let l = |of: fn(&BarLabels) -> &'static str| word(slip.language, slip.lang, of);
    let mut p = slip_text::builder(slip.language, paper);

    p.align(Alignment::Center);
    if slip.is_training {
        p.style(TextStyle {
            bold: true,
            ..Default::default()
        });
        p.textln("TRAINING");
        p.style_reset();
    }
    p.style(TextStyle {
        bold: true,
        double_height: true,
        ..Default::default()
    });
    p.textln(&l(|l| l.note_title));
    p.style_reset();
    p.separator('=');

    p.align(Alignment::Left);
    p.text_columns(&l(|l| l.date), &slip.date_time);
    p.text_columns(&l(|l| l.operator), &slip.operator);
    let pickup = slip.takeaway.as_ref().is_some_and(|m| m.pickup.is_some());
    let table = match slip.table {
        Some(t) => table_text(&l(|l| l.table), slip.table_zone.as_deref(), t),
        None if pickup => l(|l| l.takeaway),
        None => l(|l| l.direct_sale),
    };
    p.style(TextStyle {
        bold: true,
        double_height: true,
        ..Default::default()
    });
    p.textln(&table);
    p.style_reset();
    if let (Some(mark), None) = (&slip.takeaway, slip.table) {
        takeaway_block(&mut p, mark, &l(|l| l.pickup));
    }
    p.separator('-');

    slip_text::product(
        &mut p,
        slip.language,
        "",
        &slip.product_name,
        slip.zh.name.as_deref(),
    );
    match &slip.note {
        Some(note) => indented_note(
            &mut p,
            &format!("{} ", l(|l| l.note)),
            &pair(slip.language, note, slip.zh.note.as_deref(), " / "),
        ),
        None => {
            p.textln(&l(|l| l.note_removed));
        }
    }
    p.separator('-');

    p.align(Alignment::Center);
    p.textln_wrapped(invalid_disclaimer(slip.lang));
    p.feed(4);
    p.cut();
    p.build()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::labels::bar_labels;
    use crate::render::render_plain_text;

    pub(crate) fn ticket(lang: ReceiptLanguage) -> BarTicket {
        BarTicket {
            date_time: "15/06/2026 12:09:35".into(),
            operator: "Beheerder".into(),
            table: Some(3),
            table_zone: None,
            takeaway: None,
            items: vec![
                BarItem {
                    quantity: 1,
                    name: "Dry Martini".into(),
                    note: None,
                    options: Vec::new(),
                    zh: ItemZh::default(),
                },
                BarItem {
                    quantity: 1,
                    name: "Plat du jour".into(),
                    note: None,
                    options: Vec::new(),
                    zh: ItemZh::default(),
                },
            ],
            lang,
            language: SlipLanguage::default(),
            is_training: false,
        }
    }

    fn text(t: &BarTicket) -> String {
        render_plain_text(&format_bar_ticket(t, PaperWidth::Mm80))
    }

    #[test]
    fn vi_bar_the_slip_follows_the_official_example() {
        let out = crate::render::one_line(&text(&ticket(ReceiptLanguage::Fr)));
        for expected in [
            "BON DE COMMANDE",
            "15/06/2026 12:09:35",
            "Operateur",
            "Beheerder",
            "Table 3",
            "1 x Dry Martini",
            "1 x Plat du jour",
            "CECI N'EST PAS UN TICKET DE CAISSE T.V.A. VALABLE",
        ] {
            assert!(out.contains(expected), "{expected:?} missing from:\n{out}");
        }
    }

    fn takeaway_ticket(name: Option<&str>) -> BarTicket {
        let mut t = ticket(ReceiptLanguage::Fr);
        t.table = None;
        t.takeaway = Some(TakeawayMark {
            label: "E-61".into(),
            name: name.map(str::to_string),
            pickup: None,
        });
        t
    }

    #[test]
    fn a_numbered_takeaway_prints_its_number_and_name_under_the_direct_sale_line() {
        let out = crate::render::one_line(&text(&takeaway_ticket(Some("Dupont"))));
        for expected in ["Vente directe", "E-61", "Dupont", "1 x Dry Martini"] {
            assert!(out.contains(expected), "{expected:?} missing from:\n{out}");
        }
        assert!(!out.contains("Table"), "{out}");
        // No name: only the number.
        let anonymous = crate::render::one_line(&text(&takeaway_ticket(None)));
        assert!(anonymous.contains("E-61") && !anonymous.contains("Dupont"));
    }

    #[test]
    fn a_takeaway_paid_on_collection_says_so_with_its_time() {
        let mut t = takeaway_ticket(Some("Dupont"));
        t.takeaway.as_mut().unwrap().pickup = Some(Pickup {
            time: Some("19:00".into()),
        });
        let out = text(&t);
        for expected in ["A emporter", "E-61", "Dupont", "Retrait 19:00"] {
            assert!(out.contains(expected), "{expected:?} missing from:\n{out}");
        }
        assert!(!out.contains("Vente directe"), "{out}");
        // No time typed: no line for it.
        t.takeaway.as_mut().unwrap().pickup = Some(Pickup { time: None });
        assert!(!text(&t).contains("Retrait"));
        // In Chinese for a kitchen that reads it.
        t.language = SlipLanguage::Chinese;
        t.takeaway.as_mut().unwrap().pickup = Some(Pickup {
            time: Some("19:00".into()),
        });
        let zh = text(&t);
        assert!(zh.contains("外带") && zh.contains("取餐 19:00"), "{zh}");
    }

    #[test]
    fn the_takeaway_number_is_printed_in_double_width_and_double_height() {
        let bytes = format_bar_ticket(&takeaway_ticket(None), PaperWidth::Mm80);
        // GS ! 0x11 selects double width and double height, then the label follows.
        let label = b"\x1d!\x11";
        let at = bytes
            .windows(label.len())
            .position(|w| w == label)
            .expect("a double width and height size command");
        let tail = &bytes[at + label.len()..];
        assert!(
            tail.windows(4).any(|w| w == b"E-61"),
            "the number follows the size command"
        );
    }

    #[test]
    fn a_numbered_takeaway_slip_is_in_every_language_and_a_table_slip_is_unchanged() {
        for (lang, heading) in [
            (ReceiptLanguage::Fr, "Vente directe"),
            (ReceiptLanguage::Nl, "Directe verkoop"),
            (ReceiptLanguage::De, "Direktverkauf"),
        ] {
            let mut t = takeaway_ticket(None);
            t.lang = lang;
            let out = text(&t);
            assert!(out.contains(heading) && out.contains("E-61"), "{out}");
        }
        // A table keeps its table line even if a mark were attached.
        let mut table = ticket(ReceiptLanguage::Fr);
        table.takeaway = Some(TakeawayMark {
            label: "E-61".into(),
            name: None,
            pickup: None,
        });
        assert_eq!(text(&table), text(&ticket(ReceiptLanguage::Fr)));
    }

    #[test]
    fn a_note_slip_of_a_numbered_takeaway_names_the_takeaway() {
        let mut slip = note_slip(ReceiptLanguage::Fr, Some("sans wasabi"));
        slip.table = None;
        slip.takeaway = Some(TakeawayMark {
            label: "E-62".into(),
            name: Some("Martin".into()),
            pickup: None,
        });
        let out = render_plain_text(&format_note_slip(&slip, PaperWidth::Mm80));
        for expected in ["Vente directe", "E-62", "Martin", "sans wasabi"] {
            assert!(out.contains(expected), "{expected:?} missing from:\n{out}");
        }
    }

    #[test]
    fn vi_bar_a_bar_ticket_never_shows_a_price() {
        let out = text(&ticket(ReceiptLanguage::Fr));
        assert!(!out.contains('€') && !out.contains("EUR"), "{out}");
        // No amount: the only digits are the date, time, quantities and
        // the table number.
        assert!(!out.contains(",00") && !out.contains(".00"), "{out}");
    }

    #[test]
    fn vi_bar_a_correction_prints_its_negative_quantity() {
        let mut t = ticket(ReceiptLanguage::Fr);
        t.items = vec![BarItem {
            quantity: -1,
            name: "Dry Martini".into(),
            note: None,
            options: Vec::new(),
            zh: ItemZh::default(),
        }];
        assert!(text(&t).contains("-1 x Dry Martini"));
    }

    #[test]
    fn vi_bar_a_direct_sale_has_no_table() {
        let mut t = ticket(ReceiptLanguage::Fr);
        t.table = None;
        let out = text(&t);
        assert!(out.contains("Vente directe"), "{out}");
        assert!(!out.contains("Table 3"), "{out}");
    }

    #[test]
    fn vi_bar_training_is_marked() {
        let mut t = ticket(ReceiptLanguage::Fr);
        t.is_training = true;
        assert!(text(&t).contains("TRAINING"));
    }

    #[test]
    fn vi_bar_labels_follow_the_ticket_language() {
        let nl = text(&ticket(ReceiptLanguage::Nl));
        assert!(nl.contains("BESTELBON") && nl.contains("Tafel 3"), "{nl}");
        assert!(nl.contains("DIT IS GEEN GELDIG BTW-KASTICKET"), "{nl}");
        assert!(!nl.contains("Table"), "{nl}");
        let de = text(&ticket(ReceiptLanguage::De));
        assert!(
            de.contains("BESTELLSCHEIN") && de.contains("Tisch 3"),
            "{de}"
        );
        assert!(!de.contains("Table"), "{de}");
    }

    #[test]
    fn every_slip_fits_58_mm_paper() {
        for lang in [
            ReceiptLanguage::Fr,
            ReceiptLanguage::Nl,
            ReceiptLanguage::De,
        ] {
            crate::render::assert_58_mm_prints_the_80_mm_words(|paper| {
                format_bar_ticket(&ticket(lang), paper)
            });
            crate::render::assert_58_mm_prints_the_80_mm_words(|paper| {
                format_transfer_slip(&transfer(lang), paper)
            });
            crate::render::assert_58_mm_prints_the_80_mm_words(|paper| {
                format_note_slip(&note_slip(lang, Some("Sans wasabi, sauce à part")), paper)
            });
        }
    }

    #[test]
    fn vi_bar_lines_fit_the_paper() {
        let mut t = ticket(ReceiptLanguage::Fr);
        t.items[0].name = "Un article au nom vraiment tres long qui depasse la largeur".into();
        for line in text(&t).lines() {
            assert!(line.chars().count() <= 48, "too wide: {line:?}");
        }
    }

    pub(crate) fn transfer(lang: ReceiptLanguage) -> TransferSlip {
        TransferSlip {
            date_time: "15/06/2026 12:09:35".into(),
            operator: "Beheerder".into(),
            from_table: 3,
            to_table: 12,
            from_zone: None,
            to_zone: None,
            lang,
            language: SlipLanguage::default(),
            is_training: false,
        }
    }

    #[test]
    fn vi_bar_the_transfer_notice_names_both_tables_and_no_item() {
        let out = crate::render::one_line(&render_plain_text(&format_transfer_slip(
            &transfer(ReceiptLanguage::Fr),
            PaperWidth::Mm80,
        )));
        for expected in [
            "TRANSFERT DE TABLE",
            "15/06/2026 12:09:35",
            "Beheerder",
            "Table 3 -> Table 12",
            "CECI N'EST PAS UN TICKET DE CAISSE T.V.A. VALABLE",
        ] {
            assert!(out.contains(expected), "{expected:?} missing from:\n{out}");
        }
        assert!(!out.contains(" x "), "{out}");
        assert!(
            !out.contains('€') && !out.contains("EUR") && !out.contains(",00"),
            "{out}"
        );
    }

    #[test]
    fn vi_bar_the_transfer_notice_follows_the_ticket_language_and_training() {
        let nl = render_plain_text(&format_transfer_slip(
            &transfer(ReceiptLanguage::Nl),
            PaperWidth::Mm80,
        ));
        assert!(
            nl.contains("TAFELVERPLAATSING") && nl.contains("Tafel 3 -> Tafel 12"),
            "{nl}"
        );
        let mut t = transfer(ReceiptLanguage::De);
        t.is_training = true;
        let de = render_plain_text(&format_transfer_slip(&t, PaperWidth::Mm80));
        assert!(
            de.contains("TISCHWECHSEL") && de.contains("Tisch 3 -> Tisch 12"),
            "{de}"
        );
        assert!(de.contains("TRAINING"), "{de}");
        for line in de.lines() {
            assert!(line.chars().count() <= 48, "too wide: {line:?}");
        }
    }

    #[test]
    fn a_bowl_prints_its_options_under_it_then_its_note() {
        let mut t = ticket(ReceiptLanguage::Fr);
        t.items[1].options = vec!["Bouillon tomate".into(), "Piquant moyen".into()];
        t.items[1].note = Some("sans coriandre".into());
        let out = text(&t);
        let lines: Vec<&str> = out.lines().map(str::trim_end).collect();
        let at = lines
            .iter()
            .position(|l| l.contains("1 x Plat du jour"))
            .unwrap();
        assert_eq!(lines[at + 1], "   + Bouillon tomate", "{out}");
        assert_eq!(lines[at + 2], "   + Piquant moyen", "{out}");
        assert_eq!(lines[at + 3], "   > sans coriandre", "{out}");
    }

    #[test]
    fn vi_bar_an_item_note_prints_indented_under_its_item() {
        let mut t = ticket(ReceiptLanguage::Fr);
        t.items[1].note = Some("sans wasabi".into());
        let out = text(&t);
        let lines: Vec<&str> = out.lines().map(str::trim_end).collect();
        let at = lines
            .iter()
            .position(|l| l.contains("1 x Plat du jour"))
            .unwrap();
        assert_eq!(lines[at + 1], "   > sans wasabi", "{out}");
        // The other item has no note line.
        let martini = lines
            .iter()
            .position(|l| l.contains("Dry Martini"))
            .unwrap();
        assert!(!lines[martini + 1].contains('>'), "{out}");
        assert!(!out.contains('€') && !out.contains(",00"), "{out}");
    }

    #[test]
    fn vi_bar_a_long_note_wraps_under_the_first_word() {
        let mut t = ticket(ReceiptLanguage::Fr);
        t.items[0].note =
            Some("allergie arachide et fruits a coque, bien separer les ustensiles".into());
        let out = text(&t);
        for line in out.lines() {
            assert!(line.chars().count() <= 48, "too wide: {line:?}");
        }
        let lines: Vec<&str> = out.lines().collect();
        let at = lines
            .iter()
            .position(|l| l.contains("   > allergie"))
            .unwrap();
        assert!(lines[at + 1].starts_with("     "), "{out}");
    }

    pub(crate) fn note_slip(lang: ReceiptLanguage, note: Option<&str>) -> NoteSlip {
        NoteSlip {
            date_time: "15/06/2026 12:09:35".into(),
            operator: "Beheerder".into(),
            table: Some(3),
            table_zone: None,
            takeaway: None,
            product_name: "Plat du jour".into(),
            note: note.map(str::to_string),
            zh: ItemZh::default(),
            lang,
            language: SlipLanguage::default(),
            is_training: false,
        }
    }

    #[test]
    fn vi_bar_the_note_slip_names_the_item_and_the_note_without_quantity_or_amount() {
        let out = text_of(&note_slip(ReceiptLanguage::Fr, Some("sans wasabi")));
        for expected in [
            "MODIFICATION",
            "15/06/2026 12:09:35",
            "Beheerder",
            "Table 3",
            "Plat du jour",
            "Note : sans wasabi",
            "CECI N'EST PAS UN TICKET DE CAISSE T.V.A. VALABLE",
        ] {
            assert!(out.contains(expected), "{expected:?} missing from:\n{out}");
        }
        assert!(!out.contains(" x "), "{out}");
        assert!(
            !out.contains('€') && !out.contains("EUR") && !out.contains(",00"),
            "{out}"
        );
    }

    fn text_of(slip: &NoteSlip) -> String {
        crate::render::one_line(&render_plain_text(&format_note_slip(
            slip,
            PaperWidth::Mm80,
        )))
    }

    #[test]
    fn vi_bar_a_removed_note_says_so() {
        let out = text_of(&note_slip(ReceiptLanguage::Fr, None));
        assert!(out.contains("Note supprimee"), "{out}");
        assert!(!out.contains("Note :"), "{out}");
    }

    #[test]
    fn vi_bar_the_note_slip_follows_the_ticket_language_and_training() {
        let nl = text_of(&note_slip(ReceiptLanguage::Nl, Some("zonder wasabi")));
        assert!(
            nl.contains("WIJZIGING") && nl.contains("Opmerking: zonder wasabi"),
            "{nl}"
        );
        assert!(nl.contains("Tafel 3"), "{nl}");
        let mut s = note_slip(ReceiptLanguage::De, None);
        s.table = None;
        s.is_training = true;
        let de = text_of(&s);
        assert!(
            de.contains("AENDERUNG") && de.contains("Hinweis geloescht"),
            "{de}"
        );
        assert!(
            de.contains("Direktverkauf") && de.contains("TRAINING"),
            "{de}"
        );
        for line in render_plain_text(&format_note_slip(&s, PaperWidth::Mm80)).lines() {
            assert!(line.chars().count() <= 48, "too wide: {line:?}");
        }
    }

    #[test]
    fn vi_bar_a_note_prints_in_cp858_not_as_question_marks() {
        let bytes = format_note_slip(
            &note_slip(ReceiptLanguage::Fr, Some("allergie: crème, œuf, café")),
            PaperWidth::Mm80,
        );
        let out = render_plain_text(&bytes);
        assert!(
            out.contains("oeuf") && out.contains("crème") && out.contains("café"),
            "{out}"
        );
        assert!(!out.contains('?'), "{out}");
    }

    /// The slip of v1.0.0, rebuilt by hand: a slip without note, option or
    /// zone must still be these exact bytes.
    fn legacy_bytes(t: &BarTicket) -> Vec<u8> {
        let l = bar_labels(t.lang);
        let mut p = EscPosBuilder::new();
        p.align(Alignment::Center);
        if t.is_training {
            p.style(TextStyle {
                bold: true,
                ..Default::default()
            });
            p.textln("TRAINING");
            p.style_reset();
        }
        p.style(TextStyle {
            bold: true,
            double_height: true,
            ..Default::default()
        });
        p.textln(l.title);
        p.style_reset();
        p.separator('=');
        p.align(Alignment::Left);
        p.text_columns(l.date, &t.date_time);
        p.text_columns(l.operator, &t.operator);
        let table = match t.table {
            Some(n) => format!("{} {n}", l.table),
            None => l.direct_sale.to_string(),
        };
        p.style(TextStyle {
            bold: true,
            double_height: true,
            ..Default::default()
        });
        p.textln(&table);
        p.style_reset();
        p.separator('-');
        p.textln(l.items_header);
        for item in &t.items {
            p.style(TextStyle {
                bold: true,
                ..Default::default()
            });
            p.textln_wrapped(&format!("{} x {}", item.quantity, item.name));
            p.style_reset();
        }
        p.separator('-');
        p.align(Alignment::Center);
        p.textln_wrapped(invalid_disclaimer(t.lang));
        p.feed(4);
        p.cut();
        p.build()
    }

    #[test]
    fn vi_bar_a_plain_slip_is_byte_identical_to_the_one_of_v1_0_0() {
        for lang in [
            ReceiptLanguage::Fr,
            ReceiptLanguage::Nl,
            ReceiptLanguage::De,
        ] {
            for table in [Some(3), None] {
                for is_training in [false, true] {
                    let mut t = ticket(lang);
                    t.table = table;
                    t.is_training = is_training;
                    assert_eq!(format_bar_ticket(&t, PaperWidth::Mm80), legacy_bytes(&t));
                }
            }
        }
    }

    #[test]
    fn a_table_in_a_zone_is_written_with_its_letters_on_every_slip() {
        let mut t = ticket(ReceiptLanguage::Fr);
        t.table = Some(19);
        t.table_zone = Some("A".into());
        let out = text(&t);
        assert!(out.contains("Table A-19"), "{out}");
        assert!(!out.contains("Table 19"), "{out}");

        let mut n = note_slip(ReceiptLanguage::Fr, Some("sans wasabi"));
        n.table = Some(30);
        n.table_zone = Some("B".into());
        assert!(text_of(&n).contains("Table B-30"));

        let mut tr = transfer(ReceiptLanguage::Fr);
        tr.from_table = 19;
        tr.from_zone = Some("A".into());
        tr.to_table = 30;
        tr.to_zone = Some("B".into());
        let out = crate::render::one_line(&render_plain_text(&format_transfer_slip(
            &tr,
            PaperWidth::Mm80,
        )));
        assert!(out.contains("Table A-19 -> Table B-30"), "{out}");
        // Moving from a zone to a table without one keeps each table as it is written.
        tr.to_zone = None;
        let out = crate::render::one_line(&render_plain_text(&format_transfer_slip(
            &tr,
            PaperWidth::Mm80,
        )));
        assert!(out.contains("Table A-19 -> Table 30"), "{out}");
    }

    #[test]
    fn a_table_without_a_zone_keeps_the_plain_number_in_every_language() {
        for lang in [
            ReceiptLanguage::Fr,
            ReceiptLanguage::Nl,
            ReceiptLanguage::De,
        ] {
            let l = bar_labels(lang);
            let out = text(&ticket(lang));
            assert!(out.contains(&format!("{} 3", l.table)), "{out}");
        }
    }

    /// A dish with its Chinese, one without, an option and a note.
    fn bilingual(language: SlipLanguage) -> BarTicket {
        let mut t = ticket(ReceiptLanguage::Fr);
        t.language = language;
        t.items[0].name = "Bol malatang".into();
        t.items[0].options = vec!["Bouillon tomate".into()];
        t.items[0].note = Some("Sans wasabi".into());
        t.items[0].zh = ItemZh {
            name: Some("麻辣烫".into()),
            note: Some("不要芥末".into()),
            options: vec![Some("番茄汤".into())],
        };
        t
    }

    #[test]
    fn a_chinese_slip_prints_chinese_and_the_ticket_name_of_what_has_none() {
        let out = text(&bilingual(SlipLanguage::Chinese));
        for expected in [
            "点菜单",
            "桌号 3",
            "1 x 麻辣烫",
            "+ 番茄汤",
            "> 不要芥末",
            "1 x Plat du jour",
        ] {
            assert!(out.contains(expected), "{expected:?} missing from:\n{out}");
        }
        for absent in ["Bol malatang", "Bouillon", "wasabi", "BON DE COMMANDE", "?"] {
            assert!(!out.contains(absent), "{absent:?} in:\n{out}");
        }
        // The mention stays in a language of the ticket.
        assert!(
            crate::render::one_line(&out).contains("CECI N'EST PAS UN TICKET DE CAISSE"),
            "{out}"
        );
    }

    #[test]
    fn a_slip_in_both_languages_prints_the_ticket_name_under_the_chinese() {
        let out = text(&bilingual(SlipLanguage::Both));
        let lines: Vec<&str> = out.lines().map(str::trim).collect();
        let at = lines.iter().position(|l| *l == "1 x 麻辣烫").expect(&out);
        assert_eq!(lines[at + 1], "Bol malatang", "{out}");
        assert_eq!(lines[at + 2], "+ 番茄汤 / Bouillon tomate", "{out}");
        assert_eq!(lines[at + 3], "> 不要芥末 / Sans wasabi", "{out}");
        assert!(!out.contains('?'), "{out}");
    }

    #[test]
    fn the_chinese_of_an_item_changes_nothing_on_a_slip_in_the_ticket_language() {
        let mut plain = bilingual(SlipLanguage::Ticket);
        let with = format_bar_ticket(&plain, PaperWidth::Mm80);
        plain.items[0].zh = ItemZh::default();
        assert_eq!(with, format_bar_ticket(&plain, PaperWidth::Mm80));
    }
}
