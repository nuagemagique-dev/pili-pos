use pos_fiscal::event::fdm_time_in_belgium;
use pos_fiscal::ticket::{
    OriginalControlData, ReceiptLanguage, invalid_disclaimer, ticket_type_label,
};
use pos_fiscal::types::EventLabel;

use serde::{Deserialize, Serialize};

use crate::escpos::{Alignment, EscPosBuilder, PaperWidth, TextStyle};
use crate::labels::{Labels, ReportLabels, event_label_name, labels, payment_label, report_labels};
use crate::receipt::{control_data, date_and_time};

/// What the copy (event C) of a report adds to it (POS description v2.2
/// §1.8): nothing else changes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportCopy {
    /// `posDateTime` of the C event.
    pub made_at: String,
    pub control: OriginalControlData,
}

/// One FDM of a report's period (AM of 29 April 2024 art. 29 f and x, art. 30
/// k): its first and last event, as total counter and FDM time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportFdm {
    pub fdm_id: String,
    pub first_event: (i64, String),
    pub last_event: (i64, String),
}

/// Data needed to print an X or Z report on the thermal printer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportPrintData {
    /// "X" or "Z"
    pub report_type: String,
    /// Z-report sequence number (None for X)
    pub report_no: Option<i64>,
    /// Restaurant identification
    pub restaurant_name: String,
    pub restaurant_address: String,
    pub restaurant_vat: String,
    /// POS / terminal info
    pub pos_id: String,
    pub terminal_id: String,
    /// Report date range
    pub report_date: String,
    pub first_datetime: String,
    pub last_datetime: String,
    /// Employee who generated the report
    pub employee_insz: String,
    /// Whether this was generated in training mode
    pub is_training: bool,
    /// Transactions by event type
    pub event_totals: Vec<ReportEventTotal>,
    /// VAT breakdown
    pub vat_totals: Vec<ReportVatTotal>,
    /// Payment totals (payment lines, rounding excluded)
    pub payment_totals: Vec<ReportPaymentTotal>,
    /// Grand total
    pub grand_total_cents: i64,
    /// Number of drawer opens
    pub drawer_opens: i64,
    /// FDM signature data (if FDM was connected)
    pub fdm_id: Option<String>,
    pub fdm_datetime: Option<String>,
    pub short_signature: Option<String>,
    pub ticket_number: i64,
    /// Language of the printed mentions (§VI, like receipts).
    pub lang: ReceiptLanguage,
    /// The rest of the content of AM of 29 April 2024 art. 29.
    pub details: ReportDetails,
    /// Set on a copy.
    #[serde(default)]
    pub copy: Option<ReportCopy>,
}

/// Report content required by art. 29 beyond the totals above (SPF
/// example Z report of 2026-09-24).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReportDetails {
    /// Establishment unit number (art. 29 c).
    pub restaurant_est_no: String,
    pub booking_period_id: String,
    /// When the report was made (art. 29 d), Belgian time.
    pub created_at: String,
    /// Every FDM that signed an event of the report (art. 29 f, x).
    #[serde(default)]
    pub fdms: Vec<ReportFdm>,
    /// The events of the single FDM of a report stored before `fdms`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fdm_first_event: Option<(i64, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fdm_last_event: Option<(i64, String)>,
    /// Turnover per department, VAT included (art. 29 j).
    pub departments: Vec<(String, i64)>,
    /// Corrections that lowered the turnover (art. 29 v): amount.
    pub corrections_cents: i64,
    /// Refunds: tickets and amount (art. 29 s).
    pub refunds: (i64, i64),
    /// Training tickets: count and amount (art. 29 r).
    pub training: (i64, i64),
    /// Reductions per type: count and amount (art. 29 u).
    pub line_reductions: (i64, i64),
    pub event_reductions: (i64, i64),
    /// Invoices: number and amount (art. 29 w).
    pub invoices: Vec<(String, i64)>,
    /// Total of the rounding payment lines (art. 29 o).
    pub rounding_cents: i64,
    /// Payment method corrections (event F): how many, and the amount
    /// moved to another method. Absent in reports stored before.
    #[serde(default)]
    pub payment_corrections: (i64, i64),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportEventTotal {
    pub label: String,
    pub count: i64,
    pub amount_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportVatTotal {
    pub code: String,
    pub rate: f64,
    pub total_incl_cents: i64,
    pub vat_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportPaymentTotal {
    pub method: String,
    pub count: i64,
    pub amount_cents: i64,
}

/// A centered bold section title.
fn section(p: &mut EscPosBuilder, title: &str) {
    p.separator('-');
    p.align(Alignment::Center);
    p.style(TextStyle {
        bold: true,
        ..Default::default()
    });
    p.textln(title);
    p.style_reset();
    p.align(Alignment::Left);
}

/// A row: label, optional count, amount on the right.
fn count_row(p: &mut EscPosBuilder, label: &str, count: i64, amount_cents: i64) {
    p.text_columns(&format!("{label} {count}"), &fmt_price(amount_cents));
}

fn training_banner(p: &mut EscPosBuilder) {
    p.align(Alignment::Center);
    p.style(TextStyle {
        bold: true,
        double_height: true,
        double_width: true,
        ..Default::default()
    });
    p.textln("TRAINING");
    p.style_reset();
    p.separator('=');
}

/// The title ("Z CHIFFRE D'AFFAIRES") and, on a copy, the word COPIE.
fn title(p: &mut EscPosBuilder, l: &Labels, text: &str, copy: Option<&ReportCopy>) {
    p.align(Alignment::Center);
    p.style(TextStyle {
        bold: true,
        double_height: true,
        ..Default::default()
    });
    p.textln_wrapped(text);
    p.style_reset();
    if copy.is_some() {
        p.style(TextStyle {
            bold: true,
            ..Default::default()
        });
        p.textln(l.copy);
        p.style_reset();
    }
}

/// The issuer (art. 29 and 30 a, b, c).
fn issuer(p: &mut EscPosBuilder, l: &Labels, name: &str, address: &str, vat: &str, est_no: &str) {
    p.align(Alignment::Center);
    p.style(TextStyle {
        bold: true,
        ..Default::default()
    });
    p.textln_wrapped(name);
    p.style_reset();
    p.textln_wrapped(address);
    p.textln_wrapped(&format!("{}: {vat}", l.vat_no));
    if !est_no.is_empty() {
        p.textln_wrapped(&format!("{} {est_no}", l.est_unit));
    }
    p.separator('-');
    p.align(Alignment::Left);
}

/// An FDM of the period and the reference of its first and last event.
fn fdm_rows(p: &mut EscPosBuilder, rl: &ReportLabels, fdm: &ReportFdm) {
    p.text_columns("FDMID", &fdm.fdm_id);
    fdm_event_row(p, rl.first, &fdm.first_event);
    fdm_event_row(p, rl.last, &fdm.last_event);
}

fn fdm_event_row(p: &mut EscPosBuilder, label: &str, (counter, at): &(i64, String)) {
    p.text_columns(
        label,
        &format!("{counter} {}", fmt_datetime(&fdm_time_in_belgium(at))),
    );
}

/// The control data the FDM gave the copy, and when it was made.
fn copy_rows(p: &mut EscPosBuilder, l: &Labels, copy: &ReportCopy) {
    p.separator('-');
    p.align(Alignment::Left);
    p.textln_wrapped(l.copy_fdm);
    p.style(TextStyle {
        font_b: true,
        ..Default::default()
    });
    control_data(
        p,
        l,
        &copy.control.fdm_ref,
        copy.control.short_signature.as_deref(),
    );
    p.style_reset();
    let (date, time) = date_and_time(&copy.made_at);
    p.textln_wrapped(&format!("{} {date} {time}", l.copy_made_at));
}

/// The bottom of every report: it is not a VAT ticket.
fn not_a_vat_ticket(p: &mut EscPosBuilder, lang: ReceiptLanguage) {
    p.separator('=');
    p.align(Alignment::Center);
    p.style(TextStyle {
        bold: true,
        ..Default::default()
    });
    p.textln_wrapped(invalid_disclaimer(lang));
    p.style_reset();
    p.feed(4);
    p.cut();
}

/// The four Belgian VAT rates, in the order of the report.
const VAT_RATES: [(&str, f64); 4] = [("A", 21.0), ("B", 12.0), ("C", 6.0), ("D", 0.0)];

/// Format an X or Z turnover report for the thermal printer, in the
/// order of the SPF example Z report of 2026-09-24 (AM of 29 April
/// 2024 art. 29).
#[expect(
    clippy::too_many_lines,
    reason = "one top-to-bottom report layout following the SPF example Z report"
)]
pub fn format_report(data: &ReportPrintData, paper: PaperWidth) -> Vec<u8> {
    let mut p = EscPosBuilder::for_paper(paper);
    let l = labels(data.lang);
    let rl = report_labels(data.lang);
    let d = &data.details;

    // "Z CHIFFRE D'AFFAIRES" (art. 29).
    if data.is_training {
        training_banner(&mut p);
    }
    title(
        &mut p,
        l,
        &format!("{} {}", data.report_type, rl.turnover),
        data.copy.as_ref(),
    );
    issuer(
        &mut p,
        l,
        &data.restaurant_name,
        &data.restaurant_address,
        &data.restaurant_vat,
        &d.restaurant_est_no,
    );

    // ── Report identification (art. 29 d, y) ───────────────────
    let report_word = ticket_type_label(EventLabel::R, data.lang);
    p.text_columns(
        &format!("{report_word} {}", data.report_type),
        &d.created_at,
    );
    if let Some(no) = data.report_no {
        p.textln_wrapped(&format!("{} {no}", rl.report_no));
    }
    p.text_columns(l.ticket, &format!("{:06}", data.ticket_number));
    p.text_columns(rl.employee, &data.employee_insz);

    // ── Opening period (art. 29 e, f, g, h, x) ─────────────────
    section(&mut p, rl.opening_period);
    p.text_columns(l.date, &data.report_date);
    if !d.booking_period_id.is_empty() {
        p.textln("BookingPeriodId:");
        p.textln(&d.booking_period_id);
    }
    p.text_columns(rl.start, &fmt_datetime(&data.first_datetime));
    p.text_columns(rl.end, &fmt_datetime(&data.last_datetime));
    p.text_columns("POSID", &data.pos_id);
    p.text_columns("TerminalId", &data.terminal_id);
    for fdm in &d.fdms {
        fdm_rows(&mut p, rl, fdm);
    }
    if d.fdms.is_empty() {
        // No event yet, or a report stored before `fdms`.
        if let Some(ref fdm_id) = data.fdm_id {
            p.text_columns("FDMID", fdm_id);
        }
        for (label, event) in [(rl.first, &d.fdm_first_event), (rl.last, &d.fdm_last_event)] {
            if let Some(event) = event {
                fdm_event_row(&mut p, label, event);
            }
        }
    }

    // ── Turnover per event label (art. 29 i, t) ────────────────
    p.separator('-');
    for et in &data.event_totals {
        let name = event_label_name(&et.label, data.lang);
        count_row(
            &mut p,
            &format!("Event {} {name}", et.label),
            et.count,
            et.amount_cents,
        );
    }

    // ── VAT overview, every rate (art. 29 k, l, m) ─────────────
    section(&mut p, rl.vat_overview);
    let [rate, base, vat, total] = rl.vat_columns;
    p.textln(&vat_row(paper, rate, base, vat, total));
    let (mut sum_base, mut sum_vat, mut sum_total) = (0, 0, 0);
    for (code, default_rate) in VAT_RATES {
        match data.vat_totals.iter().find(|v| v.code == code) {
            Some(v) => {
                let base_cents = v.total_incl_cents - v.vat_cents;
                sum_base += base_cents;
                sum_vat += v.vat_cents;
                sum_total += v.total_incl_cents;
                p.textln(&vat_row(
                    paper,
                    &format!("{}%", fmt_rate(v.rate)),
                    &fmt_price(base_cents),
                    &fmt_price(v.vat_cents),
                    &fmt_price(v.total_incl_cents),
                ));
            }
            None => {
                p.textln(&vat_row(
                    paper,
                    &format!("{}%", fmt_rate(default_rate)),
                    "-",
                    "-",
                    "-",
                ));
            }
        }
    }
    p.textln(&vat_row(
        paper,
        rl.total_word,
        &fmt_price(sum_base),
        &fmt_price(sum_vat),
        &fmt_price(sum_total),
    ));

    // ── Departments (art. 29 j) ────────────────────────────────
    if !d.departments.is_empty() {
        section(&mut p, rl.departments);
        for (name, amount) in &d.departments {
            p.text_columns(name, &fmt_price(*amount));
        }
    }

    // ── Corrections and refunds (art. 29 s, v) ─────────────────
    section(&mut p, rl.corrections);
    p.text_columns(rl.corrections, &fmt_price(d.corrections_cents));
    section(&mut p, rl.refunds);
    count_row(&mut p, rl.refunds, d.refunds.0, d.refunds.1);

    // ── Drawer opened without a sale (art. 29 q) ───────────────
    section(&mut p, rl.drawer);
    p.textln_wrapped(&format!("{} {}", rl.drawer, data.drawer_opens));

    // ── Training tickets (art. 29 r) ───────────────────────────
    section(&mut p, rl.training);
    count_row(&mut p, rl.training_tickets, d.training.0, d.training.1);

    // ── Reductions per type (art. 29 u) ────────────────────────
    section(&mut p, rl.reductions);
    count_row(
        &mut p,
        rl.line_reductions,
        d.line_reductions.0,
        d.line_reductions.1,
    );
    count_row(
        &mut p,
        rl.event_reductions,
        d.event_reductions.0,
        d.event_reductions.1,
    );

    // ── Invoices (art. 29 w) ───────────────────────────────────
    section(&mut p, rl.invoices_title);
    if d.invoices.is_empty() {
        p.textln_wrapped(&format!("{} 0", rl.invoices));
    }
    for (no, amount) in &d.invoices {
        p.text_columns(&format!("{} {no}", rl.invoice_no), &fmt_price(*amount));
    }

    // ── Payments recorded, rounding apart (art. 29 n, o) ───────
    section(&mut p, rl.payments_title);
    for pt in &data.payment_totals {
        let method = payment_label(&pt.method, data.lang);
        p.text_columns(&method, &fmt_price(pt.amount_cents));
    }
    p.style(TextStyle {
        bold: true,
        ..Default::default()
    });
    p.text_columns(rl.payments_total, &fmt_price(data.grand_total_cents));
    p.style_reset();
    p.text_columns(rl.roundings, &fmt_price(d.rounding_cents));
    if d.payment_corrections.0 > 0 {
        count_row(
            &mut p,
            rl.payment_corrections,
            d.payment_corrections.0,
            d.payment_corrections.1,
        );
    }

    // ── FDM control data of the report event ───────────────────
    if data.fdm_datetime.is_some() || data.short_signature.is_some() {
        p.separator('-');
        p.align(Alignment::Center);
        p.style(TextStyle {
            font_b: true,
            ..Default::default()
        });
        if let Some(ref dt) = data.fdm_datetime {
            p.textln_wrapped(&format!("{} {}", l.fdm_date_time, fdm_time_in_belgium(dt)));
        }
        if let Some(ref sig) = data.short_signature {
            p.textln_wrapped(&format!("{} {sig}", l.short_signature));
        }
        p.style_reset();
    }

    if let Some(ref copy) = data.copy {
        copy_rows(&mut p, l, copy);
    }
    not_a_vat_ticket(&mut p, data.lang);
    p.build()
}

/// One row of the VAT overview: rate, base, VAT, total, across the
/// whole width of `paper`.
fn vat_row(paper: PaperWidth, rate: &str, base: &str, vat: &str, total: &str) -> String {
    match paper {
        PaperWidth::Mm80 => format!("{rate:<9}{base:>13}{vat:>13}{total:>13}"),
        PaperWidth::Mm58 => format!("{rate:<7}{base:>9}{vat:>9}{total:>10}"),
    }
}

/// A VAT rate without needless decimals ("21", "5,5").
fn fmt_rate(rate: f64) -> String {
    if (rate - rate.round()).abs() < f64::EPSILON {
        format!("{:.0}", rate + 0.0)
    } else {
        format!("{rate}").replace('.', ",")
    }
}

// ── User report (M182 X / M183 Z / M184 combined Z) ────────────

/// Data needed to print a user report on the thermal printer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserReportPrintData {
    /// "X" or "Z"
    pub report_type: String,
    /// Z-report sequence number (None for X)
    pub report_no: Option<i64>,
    pub restaurant_name: String,
    pub restaurant_address: String,
    pub restaurant_vat: String,
    /// Establishment unit number (art. 30 c).
    #[serde(default)]
    pub restaurant_est_no: String,
    /// The till (art. 30 e).
    #[serde(default)]
    pub pos_id: String,
    pub terminal_id: String,
    pub report_date: String,
    /// When the report was made (art. 30 d), Belgian time.
    #[serde(default)]
    pub created_at: String,
    pub employee_insz: String,
    pub is_training: bool,
    pub users: Vec<UserReportUser>,
    /// Every FDM that signed an event of the report (art. 30 k).
    #[serde(default)]
    pub fdms: Vec<ReportFdm>,
    pub fdm_id: Option<String>,
    pub fdm_datetime: Option<String>,
    pub short_signature: Option<String>,
    pub ticket_number: i64,
    /// Language of the printed mentions (§VI, like receipts).
    pub lang: ReceiptLanguage,
    /// Set on a copy.
    #[serde(default)]
    pub copy: Option<ReportCopy>,
}

/// Per-operator block of the user report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserReportUser {
    /// The user's name (art. 30 f).
    #[serde(default)]
    pub name: String,
    pub insz: String,
    pub first_datetime: String,
    pub last_datetime: String,
    pub total_cents: i64,
    pub payments: Vec<ReportPaymentTotal>,
    /// ("`WORK_IN"/"WORK_OUT`", posDateTime) registrations of the day.
    pub social_events: Vec<(String, String)>,
}

/// One user: turnover, first and last event, registrations, payments.
fn user_rows(
    p: &mut EscPosBuilder,
    rl: &ReportLabels,
    user: &UserReportUser,
    lang: ReceiptLanguage,
) {
    p.style(TextStyle {
        bold: true,
        ..Default::default()
    });
    if !user.name.is_empty() {
        p.textln_wrapped(&user.name);
    }
    p.text_columns(&format!("INSZ {}", user.insz), &fmt_price(user.total_cents));
    p.style_reset();
    p.text_columns(
        &format!("  {}", rl.first_event),
        &fmt_datetime(&user.first_datetime),
    );
    p.text_columns(
        &format!("  {}", rl.last_event),
        &fmt_datetime(&user.last_datetime),
    );
    for (op, dt) in &user.social_events {
        let label = match op.as_str() {
            "WORK_IN" => format!("  {}", rl.punch_in),
            "WORK_OUT" => format!("  {}", rl.punch_out),
            other => other.to_string(),
        };
        p.text_columns(&label, &fmt_datetime(dt));
    }
    for pt in &user.payments {
        let method = payment_label(&pt.method, lang);
        p.text_columns(
            &format!("  {} ({}x)", method, pt.count),
            &fmt_price(pt.amount_cents),
        );
    }
    p.separator('-');
}

/// Format a user report (per-operator turnover + presence) for the
/// thermal printer, with the content of AM of 29 April 2024 art. 30.
/// Printed as a second sequential ticket after the financial Z (M184)
/// or on demand for the user X (M182).
pub fn format_user_report(data: &UserReportPrintData, paper: PaperWidth) -> Vec<u8> {
    let mut p = EscPosBuilder::for_paper(paper);
    let l = labels(data.lang);
    let rl = report_labels(data.lang);

    if data.is_training {
        training_banner(&mut p);
    }
    title(
        &mut p,
        l,
        &format!("{} {}", data.report_type, rl.users),
        data.copy.as_ref(),
    );
    issuer(
        &mut p,
        l,
        &data.restaurant_name,
        &data.restaurant_address,
        &data.restaurant_vat,
        &data.restaurant_est_no,
    );

    // ── Report identification (art. 30 d, e, k, l) ─────────────
    let report_word = ticket_type_label(EventLabel::R, data.lang);
    p.text_columns(
        &format!("{report_word} {}", data.report_type),
        &data.created_at,
    );
    if let Some(no) = data.report_no {
        p.textln_wrapped(&format!("{} {no}", rl.report_no));
    }
    p.text_columns(l.ticket, &format!("{:06}", data.ticket_number));
    p.text_columns(rl.employee, &data.employee_insz);
    p.text_columns(l.date, &data.report_date);
    if !data.pos_id.is_empty() {
        p.text_columns("POSID", &data.pos_id);
    }
    p.text_columns("TerminalId", &data.terminal_id);
    for fdm in &data.fdms {
        fdm_rows(&mut p, rl, fdm);
    }
    p.separator('=');

    // ── Each user (art. 30 f, g, h, i, j) ──────────────────────
    for user in &data.users {
        user_rows(&mut p, rl, user, data.lang);
    }

    let grand_total: i64 = data.users.iter().map(|u| u.total_cents).sum();
    p.style(TextStyle {
        bold: true,
        double_height: true,
        ..Default::default()
    });
    p.text_columns(l.total, &fmt_price(grand_total));
    p.style_reset();

    if let Some(ref fdm_id) = data.fdm_id {
        p.separator('=');
        p.align(Alignment::Center);
        p.style(TextStyle {
            font_b: true,
            ..Default::default()
        });
        p.textln_wrapped(&format!("FDM: {fdm_id}"));
        if let Some(ref dt) = data.fdm_datetime {
            p.textln(&fdm_time_in_belgium(dt));
        }
        if let Some(ref sig) = data.short_signature {
            p.textln_wrapped(&format!("Sig: {sig}"));
        }
        p.style_reset();
    }

    if let Some(ref copy) = data.copy {
        copy_rows(&mut p, l, copy);
    }
    not_a_vat_ticket(&mut p, data.lang);
    p.build()
}

// ── Helpers ────────────────────────────────────────────────────

fn fmt_price(cents: i64) -> String {
    // Belgian notation: decimal comma.
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    format!("{sign}{},{:02}", abs / 100, abs % 100)
}

fn fmt_datetime(s: &str) -> String {
    // Extract "YYYY-MM-DD HH:MM" from various datetime formats
    match (s.get(..10), s.get(11..16)) {
        (Some(date), Some(time)) => format!("{date} {time}"),
        _ => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datetimes_with_non_ascii_text_do_not_panic() {
        assert_eq!(fmt_datetime("2026-04-12 11:30:00"), "2026-04-12 11:30");
        // 16+ bytes with a multi-byte char straddling offset 10.
        let odd = "2026-04-1é 11:30:00";
        assert_eq!(fmt_datetime(odd), odd);
        assert_eq!(fmt_datetime("short"), "short");
    }

    /// The FDM answers in UTC: a report shows its times in Belgian time,
    /// like the POS times beside them, and leaves its own data alone.
    #[test]
    fn reports_print_the_fdm_times_in_belgian_time() {
        let mut data = sample_report_data("Z");
        data.fdm_datetime = Some("2026-12-25T18:03:43Z".into());
        data.details.fdms = vec![fdm("CBX01000042")];
        let text = crate::render::render_plain_text(&format_report(&data, PaperWidth::Mm80));
        assert!(text.contains("28 2026-12-25 18:50"), "{text}");
        assert!(text.contains("42 2026-12-26 00:30"), "{text}");
        assert!(text.contains("2026-12-25T19:03:43+01:00"), "{text}");
        assert!(!text.contains("43Z"), "{text}");
    }

    fn fdm(id: &str) -> ReportFdm {
        ReportFdm {
            fdm_id: id.into(),
            first_event: (28, "2026-12-25T17:50:58Z".into()),
            last_event: (42, "2026-12-25T23:30:00Z".into()),
        }
    }

    /// An FDM replaced during the day: both are on the report.
    #[test]
    fn reports_name_every_fdm_of_the_period() {
        let mut turnover = sample_report_data("Z");
        turnover.details.fdms = vec![fdm("CBX01000042"), fdm("CBX01000043")];
        let mut users = sample_user_report("Z");
        users.fdms.clone_from(&turnover.details.fdms);
        for bytes in [
            format_report(&turnover, PaperWidth::Mm80),
            format_user_report(&users, PaperWidth::Mm80),
        ] {
            let text = crate::render::render_plain_text(&bytes);
            for id in ["CBX01000042", "CBX01000043"] {
                assert!(text.contains(&format!("FDMID{id:>43}")), "{text}");
            }
            assert_eq!(text.matches("28 2026-12-25 18:50").count(), 2, "{text}");
        }
    }

    /// A report of a request stored by an older version still prints.
    #[test]
    fn a_report_stored_before_the_fdm_list_prints_its_fdm() {
        let mut stored = serde_json::to_value(sample_report_data("Z")).unwrap();
        stored["fdm_id"] = "CBX01000042".into();
        stored.as_object_mut().unwrap().remove("copy");
        let details = stored["details"].as_object_mut().unwrap();
        details.remove("fdms");
        details.insert(
            "fdm_first_event".into(),
            serde_json::json!([28, "2026-12-25T17:50:58Z"]),
        );
        let data: ReportPrintData = serde_json::from_value(stored).unwrap();
        let text = crate::render::render_plain_text(&format_report(&data, PaperWidth::Mm80));
        assert!(text.contains("CBX01000042"), "{text}");
        assert!(text.contains("28 2026-12-25 18:50"), "{text}");
    }

    fn sample_report_data(report_type: &str) -> ReportPrintData {
        ReportPrintData {
            report_type: report_type.to_string(),
            report_no: if report_type == "Z" { Some(1) } else { None },
            restaurant_name: "Tokyo Sushi Bar".to_string(),
            restaurant_address: "Rue Test 1, 1000 Bruxelles".to_string(),
            restaurant_vat: "BE0499999960".to_string(),
            pos_id: "CFOD0061234567".to_string(),
            terminal_id: "POS1".to_string(),
            report_date: "2026-04-12".to_string(),
            first_datetime: "2026-04-12 11:30:00".to_string(),
            last_datetime: "2026-04-12 22:15:00".to_string(),
            employee_insz: "94060242576".to_string(),
            is_training: false,
            event_totals: vec![
                ReportEventTotal {
                    label: "N".to_string(),
                    count: 42,
                    amount_cents: 382_500,
                },
                ReportEventTotal {
                    label: "P".to_string(),
                    count: 3,
                    amount_cents: 0,
                },
            ],
            vat_totals: vec![
                ReportVatTotal {
                    code: "A".to_string(),
                    rate: 21.0,
                    total_incl_cents: 45000,
                    vat_cents: 7810,
                },
                ReportVatTotal {
                    code: "B".to_string(),
                    rate: 12.0,
                    total_incl_cents: 337_500,
                    vat_cents: 36161,
                },
            ],
            payment_totals: vec![
                ReportPaymentTotal {
                    method: "cash".to_string(),
                    count: 18,
                    amount_cents: 156_000,
                },
                ReportPaymentTotal {
                    method: "card".to_string(),
                    count: 24,
                    amount_cents: 226_500,
                },
            ],
            grand_total_cents: 382_500,
            drawer_opens: 18,
            fdm_id: None,
            fdm_datetime: None,
            short_signature: None,
            ticket_number: 45,
            lang: ReceiptLanguage::Fr,
            details: ReportDetails::default(),
            copy: None,
        }
    }

    #[test]
    fn x_report_contains_header() {
        let data = sample_report_data("X");
        let bytes = format_report(&data, PaperWidth::Mm80);
        assert!(bytes.windows(9).any(|w| w == b"RAPPORT X"));
    }

    #[test]
    fn z_report_contains_sequence_number() {
        let data = sample_report_data("Z");
        let bytes = format_report(&data, PaperWidth::Mm80);
        // Title is printed with double-width/height so look for
        // "RAPPORT" substring which appears in the byte stream.
        assert!(bytes.windows(7).any(|w| w == b"RAPPORT"));
    }

    #[test]
    fn a_report_says_it_is_not_a_vat_ticket() {
        for kind in ["X", "Z"] {
            let text = crate::render::render_plain_text(&format_report(
                &sample_report_data(kind),
                PaperWidth::Mm80,
            ));
            assert!(
                crate::render::one_line(&text)
                    .contains("CECI N'EST PAS UN TICKET DE CAISSE T.V.A. VALABLE"),
                "{text}"
            );
        }
    }

    #[test]
    fn report_contains_restaurant_name() {
        let data = sample_report_data("X");
        let bytes = format_report(&data, PaperWidth::Mm80);
        assert!(bytes.windows(15).any(|w| w == b"Tokyo Sushi Bar"));
    }

    #[test]
    fn report_contains_vat_section() {
        let data = sample_report_data("X");
        let bytes = format_report(&data, PaperWidth::Mm80);
        assert!(bytes.windows(3).any(|w| w == b"TVA"));
    }

    #[test]
    fn report_contains_payment_section() {
        let data = sample_report_data("X");
        let bytes = format_report(&data, PaperWidth::Mm80);
        assert!(bytes.windows(9).any(|w| w == b"PAIEMENTS"));
    }

    #[test]
    fn report_ends_with_cut() {
        let data = sample_report_data("X");
        let bytes = format_report(&data, PaperWidth::Mm80);
        assert!(bytes.windows(4).any(|w| w == [0x1D, b'V', 66, 3]));
    }

    #[test]
    fn training_report_has_banner() {
        let mut data = sample_report_data("X");
        data.is_training = true;
        let bytes = format_report(&data, PaperWidth::Mm80);
        assert!(bytes.windows(8).any(|w| w == b"TRAINING"));
    }

    fn sample_user_report(report_type: &str) -> UserReportPrintData {
        UserReportPrintData {
            report_type: report_type.to_string(),
            report_no: if report_type == "Z" { Some(1) } else { None },
            restaurant_name: "Tokyo Sushi Bar".to_string(),
            restaurant_address: "Rue Test 1, 1000 Bruxelles".to_string(),
            restaurant_vat: "BE0499999960".to_string(),
            restaurant_est_no: "2000000042".to_string(),
            pos_id: "CFOD0061234567".to_string(),
            terminal_id: "POS1".to_string(),
            report_date: "2026-04-12".to_string(),
            created_at: "12/04/26 22:16:00".to_string(),
            employee_insz: "94060242576".to_string(),
            is_training: false,
            fdms: vec![fdm("CBX01000042")],
            users: vec![UserReportUser {
                name: "Li Wei".to_string(),
                insz: "12345678901".to_string(),
                first_datetime: "2026-04-12 11:30:00".to_string(),
                last_datetime: "2026-04-12 22:15:00".to_string(),
                total_cents: 12500,
                payments: vec![ReportPaymentTotal {
                    method: "cash".to_string(),
                    count: 3,
                    amount_cents: 12500,
                }],
                social_events: vec![
                    ("WORK_IN".to_string(), "2026-04-12 11:30:00".to_string()),
                    ("WORK_OUT".to_string(), "2026-04-12 22:15:00".to_string()),
                ],
            }],
            fdm_id: Some("CBX01000042".to_string()),
            fdm_datetime: Some("2026-04-12T22:16:00+02:00".to_string()),
            short_signature: None,
            ticket_number: 46,
            lang: ReceiptLanguage::Fr,
            copy: None,
        }
    }

    #[test]
    fn user_report_contains_insz_and_pointages() {
        let bytes = format_user_report(&sample_user_report("Z"), PaperWidth::Mm80);
        assert!(bytes.windows(16).any(|w| w == b"INSZ 12345678901"));
        assert!(bytes.windows(12).any(|w| w == b"Pointage IN:"));
        assert!(bytes.windows(13).any(|w| w == b"Pointage OUT:"));
    }

    #[test]
    fn user_report_has_fdm_block_and_cut() {
        let bytes = format_user_report(&sample_user_report("X"), PaperWidth::Mm80);
        assert!(bytes.windows(16).any(|w| w == b"FDM: CBX01000042"));
        assert!(bytes.windows(4).any(|w| w == [0x1D, b'V', 66, 3]));
    }

    // ── Width invariant on transactional rows ───────────────────

    #[test]
    fn report_rows_never_exceed_paper_width_even_with_long_payment_names() {
        let mut data = sample_report_data("X");
        data.payment_totals.push(ReportPaymentTotal {
            method: "Some Very Long Custom Payment Provider Name".to_string(),
            count: 999_999,
            amount_cents: i64::MAX / 2,
        });
        let text = crate::render::render_plain_text(&format_report(&data, PaperWidth::Mm80));
        for line in text.lines() {
            assert!(
                line.chars().count() <= 48,
                "line exceeds 48 columns ({} chars): {line:?}",
                line.chars().count()
            );
        }
    }

    #[test]
    fn user_report_rows_never_exceed_paper_width_even_with_long_insz_context() {
        let mut data = sample_user_report("Z");
        data.users[0].payments.push(ReportPaymentTotal {
            method: "Another Extremely Long Payment Method Label".to_string(),
            count: 1,
            amount_cents: 999_999_999,
        });
        let text = crate::render::render_plain_text(&format_user_report(&data, PaperWidth::Mm80));
        for line in text.lines() {
            assert!(
                line.chars().count() <= 48,
                "line exceeds 48 columns ({} chars): {line:?}",
                line.chars().count()
            );
        }
    }

    #[test]
    fn training_user_report_has_banner() {
        let mut data = sample_user_report("X");
        data.is_training = true;
        let bytes = format_user_report(&data, PaperWidth::Mm80);
        assert!(bytes.windows(8).any(|w| w == b"TRAINING"));
    }

    #[test]
    fn x_report_has_no_report_no_but_z_does() {
        let x = format_report(&sample_report_data("X"), PaperWidth::Mm80);
        let x_text = crate::render::render_plain_text(&x);
        assert!(x_text.contains("X CHIFFRE D'AFFAIRES"));
        assert!(!x_text.contains("Rapport nr."));

        let z = format_report(&sample_report_data("Z"), PaperWidth::Mm80);
        let z_text = crate::render::render_plain_text(&z);
        assert!(z_text.contains("Z CHIFFRE D'AFFAIRES"));
        assert!(z_text.contains("Rapport nr. 1"));
    }
}
