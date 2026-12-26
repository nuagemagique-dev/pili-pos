//! Every paper the POS prints, checked together: at the bottom, in the exact
//! words, that it is not a VAT ticket (AM of 29 April 2024, art. 38). Only
//! the VAT ticket and its copy go without (POS description v2.2,
//! event COPY).

use pos_fiscal::ticket::{ReceiptLanguage, invalid_disclaimer};
use pos_fiscal::types::EventLabel;

use crate::escpos::PaperWidth;
use crate::render::{one_line, render_plain_text_for};
use crate::slip_text::SlipLanguage;
use crate::{
    allergen_sheet, bar_ticket, customer_slip, gift_voucher, invoice, kitchen_ticket, receipt,
    report, sales_report,
};

/// The functions that build bytes and are no paper of their own.
const NOT_A_PAPER: [(&str, &str); 3] = [
    ("format_drawer_open", "opens the drawer, prints nothing"),
    ("kick_drawer_bytes", "opens the drawer, prints nothing"),
    ("reprint_heading", "goes before a slip, on the same paper"),
];

/// The slips of the bar and the kitchen: never an amount.
const PREPARATION_SLIPS: [&str; 4] = [
    "format_bar_ticket",
    "format_note_slip",
    "format_transfer_slip",
    "format_kitchen_ticket",
];

fn code(lang: ReceiptLanguage) -> &'static str {
    match lang {
        ReceiptLanguage::Fr => "fr",
        ReceiptLanguage::Nl => "nl",
        ReceiptLanguage::De => "de",
    }
}

/// One of each paper that is not a VAT ticket, under the name of the function
/// that lays it out. A new paper goes here.
fn papers(
    lang: ReceiptLanguage,
    language: SlipLanguage,
    paper: PaperWidth,
) -> Vec<(&'static str, Vec<u8>)> {
    let mut bar = bar_ticket::tests::ticket(lang);
    bar.language = language;
    let mut note = bar_ticket::tests::note_slip(lang, Some("sans wasabi"));
    note.language = language;
    let mut transfer = bar_ticket::tests::transfer(lang);
    transfer.language = language;
    let mut kitchen = kitchen_ticket::tests::sample();
    kitchen.lang = lang;
    kitchen.language = language;
    let mut customer = customer_slip::tests::sample();
    customer.lang = lang;
    let voucher = gift_voucher::tests::voucher(code(lang));
    let balance = gift_voucher::BalanceSlip {
        establishment: "Restaurant Demo".into(),
        code_last4: "9012".into(),
        balance_cents: 3150,
        expires_on: "17.10.2027".into(),
        lang: code(lang).into(),
        training: false,
    };
    let mut bill = invoice::tests::sample();
    bill.lang = lang;
    let mut z = report::tests::sample_report_data("Z");
    z.lang = lang;
    let mut users = report::tests::sample_user_report("Z");
    users.lang = lang;

    let mut all = vec![
        (
            "format_bar_ticket",
            bar_ticket::format_bar_ticket(&bar, paper),
        ),
        (
            "format_note_slip",
            bar_ticket::format_note_slip(&note, paper),
        ),
        (
            "format_transfer_slip",
            bar_ticket::format_transfer_slip(&transfer, paper),
        ),
        (
            "format_kitchen_ticket",
            kitchen_ticket::format_kitchen_ticket(&kitchen, paper),
        ),
        (
            "format_customer_slip",
            customer_slip::format_customer_slip(&customer, paper),
        ),
        (
            "format_gift_voucher",
            gift_voucher::format_gift_voucher(&voucher, paper),
        ),
        (
            "format_balance_slip",
            gift_voucher::format_balance_slip(&balance, paper),
        ),
        (
            "format_allergen_sheet",
            allergen_sheet::format_allergen_sheet(&allergen_sheet::tests::sheet(code(lang)), paper),
        ),
        ("format_invoice", invoice::format_invoice(&bill, paper)),
        ("format_report", report::format_report(&z, paper)),
        (
            "format_user_report",
            report::format_user_report(&users, paper),
        ),
        (
            "format_sales_report",
            sales_report::format_sales_report(&sales_report::tests::sample(lang), paper),
        ),
    ];
    // The pre-bill (P), the training ticket and the copy of either.
    for label in [EventLabel::P, EventLabel::T, EventLabel::C] {
        let mut ticket = receipt::tests::sample_ticket();
        ticket.lang = lang;
        ticket.event_label = label;
        all.push(("format_receipt", receipt::format_receipt(&ticket, paper)));
    }
    all
}

const LANGUAGES: [ReceiptLanguage; 3] = [
    ReceiptLanguage::Fr,
    ReceiptLanguage::Nl,
    ReceiptLanguage::De,
];

/// Every paper in every language, slip language and paper width, rendered.
fn rendered() -> Vec<(ReceiptLanguage, &'static str, String)> {
    let mut all = Vec::new();
    for lang in LANGUAGES {
        for language in [
            SlipLanguage::Ticket,
            SlipLanguage::Chinese,
            SlipLanguage::Both,
        ] {
            for paper in [PaperWidth::Mm80, PaperWidth::Mm58] {
                for (name, bytes) in papers(lang, language, paper) {
                    all.push((lang, name, render_plain_text_for(&bytes, paper)));
                }
            }
        }
    }
    all
}

#[test]
fn the_mention_has_the_exact_words_of_the_decree() {
    assert_eq!(
        invalid_disclaimer(ReceiptLanguage::Fr),
        "CECI N'EST PAS UN TICKET DE CAISSE T.V.A. VALABLE"
    );
}

#[test]
fn every_paper_but_the_vat_ticket_ends_with_the_mention() {
    let mut missing = std::collections::BTreeSet::new();
    for (lang, name, text) in rendered() {
        // The paper ends at the cut.
        let body = one_line(text.split('✂').next().unwrap_or_default());
        if !body.ends_with(invalid_disclaimer(lang)) {
            missing.insert(name);
        }
    }
    assert!(missing.is_empty(), "no mention at the bottom: {missing:?}");
}

#[test]
fn the_vat_ticket_does_not_deny_itself() {
    let ticket = receipt::tests::sample_ticket();
    let text = render_plain_text_for(
        &receipt::format_receipt(&ticket, PaperWidth::Mm80),
        PaperWidth::Mm80,
    );
    assert!(!one_line(&text).contains(invalid_disclaimer(ticket.lang)));
}

#[test]
fn a_bar_or_kitchen_slip_never_shows_an_amount() {
    for (_, name, text) in rendered() {
        if !PREPARATION_SLIPS.contains(&name) {
            continue;
        }
        let amount = text.split_whitespace().find(|word| {
            word.contains('€')
                || word.split_once([',', '.']).is_some_and(|(euros, cents)| {
                    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
                    digits(euros) && cents.len() == 2 && digits(cents)
                })
        });
        assert_eq!(amount, None, "{name}:\n{text}");
    }
}

/// The names of the functions of `source` that return the bytes of a print,
/// tests left out.
fn byte_builders(source: &str) -> Vec<String> {
    let code = source.split("#[cfg(test)]\nmod ").next().unwrap_or("");
    let code = code
        .split("#[cfg(test)]\npub(crate) mod ")
        .next()
        .unwrap_or("");
    code.split("fn ")
        .skip(1)
        .filter(|f| {
            f.split('{')
                .next()
                .is_some_and(|head| head.trim_end().ends_with("-> Vec<u8>"))
        })
        .filter_map(|f| f.split(['(', '<']).next().map(str::to_string))
        .collect()
}

/// A new paper that is not listed above fails here, wherever it is written.
#[test]
fn every_paper_of_the_pos_is_listed_here() {
    // What builds or carries bytes for every paper, and writes none itself.
    const PLUMBING: [&str; 6] = [
        "escpos.rs",
        "epos.rs",
        "lane.rs",
        "transport.rs",
        "render.rs",
        "papers.rs",
    ];
    let listed: Vec<&str> = papers(ReceiptLanguage::Fr, SlipLanguage::Ticket, PaperWidth::Mm80)
        .into_iter()
        .map(|(name, _)| name)
        .chain(NOT_A_PAPER.map(|(name, _)| name))
        .collect();

    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = 0;
    for entry in std::fs::read_dir(src).unwrap() {
        let path = entry.unwrap().path();
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        if PLUMBING.contains(&file.as_str()) {
            continue;
        }
        for name in byte_builders(&std::fs::read_to_string(&path).unwrap()) {
            assert!(
                listed.contains(&name.as_str()),
                "{file}: `{name}` prints a paper this test does not know"
            );
            found += 1;
        }
    }
    assert_eq!(found, 16, "a print function moved out of the test's sight");

    // Papers are laid out in this crate only.
    let engine = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../pos-engine/src");
    let mut folders = vec![engine];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                assert!(!source.contains("EscPosBuilder"), "{}", path.display());
            }
        }
    }
}
