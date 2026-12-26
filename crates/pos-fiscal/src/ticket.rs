use serde::{Deserialize, Serialize};

use crate::response::{FdmReference, SignResult, VatCalcItem};
use crate::text::fdm_text;
use crate::types::EventLabel;

/// Language of the printed fiscal ticket.
///
/// §VI of the certification manual requires the official ticket
/// mentions in a national language (FR/NL/DE). The exact FR wording
/// comes from the POS detailed description v2.2; NL from the GKS
/// circulars ("DIT IS GEEN GELDIG BTW-KASTICKET"); DE is the official
/// -style translation, to be cross-checked against the DE spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReceiptLanguage {
    #[default]
    Fr,
    Nl,
    De,
}

impl ReceiptLanguage {
    /// Map a POS display-language code to a ticket language.
    /// Non-official languages (zh, en, ja…) fall back to FR - the
    /// fiscal ticket must be in a Belgian national language.
    pub fn from_code(code: &str) -> Self {
        match code {
            "nl" => Self::Nl,
            "de" => Self::De,
            _ => Self::Fr,
        }
    }

    /// Language code used for catalogue translations (`translations.lang`).
    pub fn code(self) -> &'static str {
        match self {
            Self::Fr => "fr",
            Self::Nl => "nl",
            Self::De => "de",
        }
    }
}

/// All data needed to print a fiscal ticket / VAT receipt.
/// Built from order data + FDM `SignResult` response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FiscalTicket {
    // ── Restaurant identification ──
    pub restaurant_name: String,
    pub restaurant_address: String,
    pub restaurant_vat: String,
    pub restaurant_est_no: String,
    /// Legal name of the issuer ("Denomination legale", AM of 29 April
    /// 2024 art. 20 b); the commercial name when they are the same.
    #[serde(default)]
    pub restaurant_legal_name: String,

    // ── Transaction data ──
    pub pos_id: String,
    /// POS software version (`posSwVersion`), printed with `pos_id`
    /// (manual §VI row V).
    #[serde(default)]
    pub pos_sw_version: String,
    pub terminal_id: String,
    /// Input device identification echoed by the FDM (`deviceId`,
    /// the terminal's MAC address - manual §VI row VII).
    #[serde(default)]
    pub device_id: String,
    /// User identification printed on the ticket (manual §VI row
    /// VIII): the operator's name, never the INSZ.
    #[serde(default)]
    pub operator: String,
    pub pos_datetime: String,
    pub ticket_number: i64,
    pub event_label: EventLabel,
    pub is_training: bool,

    // ── Line items ──
    pub lines: Vec<TicketLine>,

    // ── Totals ──
    pub subtotal: f64,
    pub total: f64,

    // ── VAT breakdown ──
    pub vat_breakdown: Vec<VatCalcItem>,

    // ── Payment ──
    pub payments: Vec<TicketPayment>,
    pub rounding: Option<f64>,

    // ── FDM control data (from SignResult) ──
    pub fdm_ref: Option<FdmReference>,
    pub short_signature: Option<String>,
    pub verification_url: Option<String>,
    pub footer: Vec<String>,

    // ── Ticket labels ──
    pub ticket_type_label: String,
    pub is_refund: bool,
    /// Language of the printed mentions (defaults to FR for tickets
    /// archived before this field existed).
    #[serde(default)]
    pub lang: ReceiptLanguage,
    /// Control data of the event this ticket refers to (the sale a
    /// refund reverses, the event a copy reproduces), printed under
    /// "Informations FDM d'origine".
    #[serde(default)]
    pub original: Option<OriginalControlData>,
    /// Copies only: the control data the copied ticket itself referred to
    /// (the sale, on the copy of a refund). A copy keeps every field of
    /// its original.
    #[serde(default)]
    pub original_of_original: Option<OriginalControlData>,
    /// Copies only: when the copy was made (`posDateTime` of the C
    /// event), printed as "copie etablie le" (POS description v2.2
    /// §1.8).
    #[serde(default)]
    pub copy_made_at: Option<String>,
    /// A sale closed without payment (the customer left without
    /// paying, Advanced Set UC4109): its `financials` is empty and the
    /// ticket says so where the payments would be.
    #[serde(default)]
    pub unpaid: bool,
}

/// The control data of an earlier signed event (POS description v2.2
/// §6.6: fdmId, fdmDateTime, eventLabel, counters, shortSignature).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OriginalControlData {
    pub fdm_ref: FdmReference,
    pub short_signature: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TicketLine {
    pub quantity: f64,
    pub description: String,
    pub unit_price: f64,
    pub total: f64,
    pub vat_code: String,
    /// A weighed line: `quantity` is in kilograms and `unit_price` is per
    /// kilo. Absent on every other line and in older stored tickets.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub weighed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TicketPayment {
    pub method: String,
    pub amount: f64,
    /// The card brand a linked terminal returned ("Bancontact"):
    /// printed after the method. Absent for every other payment, and in
    /// tickets stored before the field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brand: Option<String>,
}

/// Parameters for building a `FiscalTicket`.
#[derive(Debug)]
pub struct TicketParams<'a> {
    /// The `posSwVersion` printed on the ticket.
    pub identity: &'a crate::identity::SoftwareIdentity,
    pub result: &'a SignResult,
    pub restaurant_name: &'a str,
    pub restaurant_address: &'a str,
    pub restaurant_vat: &'a str,
    pub restaurant_est_no: &'a str,
    /// Legal name of the issuer; empty when it is `restaurant_name`.
    pub restaurant_legal_name: &'a str,
    pub lines: Vec<TicketLine>,
    pub payments: Vec<TicketPayment>,
    pub total: f64,
    pub is_training: bool,
    /// Rounding amount in euros (e.g. 0.02 or -0.01). None for card.
    pub rounding: Option<f64>,
    /// Language of the printed mentions.
    pub lang: ReceiptLanguage,
    /// Name of the user who registered the event (row VIII).
    pub operator: &'a str,
}

/// A ticket without the FDM's answer: stored with a sign request, so the
/// ticket is the same whenever the answer comes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TicketDraft {
    pub restaurant_name: String,
    pub restaurant_address: String,
    pub restaurant_vat: String,
    pub restaurant_est_no: String,
    pub restaurant_legal_name: String,
    pub lines: Vec<TicketLine>,
    pub payments: Vec<TicketPayment>,
    pub total: f64,
    pub is_training: bool,
    pub rounding: Option<f64>,
    pub lang: ReceiptLanguage,
    pub operator: String,
    #[serde(default)]
    pub unpaid: bool,
    /// The event it refers to (the sale a refund reverses).
    #[serde(default)]
    pub original: Option<OriginalControlData>,
}

impl TicketDraft {
    /// The terminal's identity and mode, `lines` and `payments`.
    pub fn new(
        config: &pos_core::config::PosConfig,
        lines: Vec<TicketLine>,
        payments: Vec<TicketPayment>,
        total: f64,
        operator: &str,
    ) -> Self {
        Self {
            restaurant_name: config.restaurant_name.clone(),
            restaurant_address: config.restaurant_address.clone(),
            restaurant_vat: config.restaurant_vat.clone(),
            restaurant_est_no: config.restaurant_est_no.clone(),
            restaurant_legal_name: config.legal_name().to_string(),
            lines,
            payments,
            total,
            is_training: config.training_mode,
            rounding: None,
            lang: ReceiptLanguage::from_code(&config.language),
            operator: operator.to_string(),
            unpaid: false,
            original: None,
        }
    }
}

impl FiscalTicket {
    /// The ticket of `draft`, signed as `result`.
    pub fn from_draft(
        draft: &TicketDraft,
        result: &SignResult,
        identity: &crate::identity::SoftwareIdentity,
    ) -> Self {
        let mut ticket = Self::from_sign_result(TicketParams {
            identity,
            result,
            restaurant_name: &draft.restaurant_name,
            restaurant_address: &draft.restaurant_address,
            restaurant_vat: &draft.restaurant_vat,
            restaurant_est_no: &draft.restaurant_est_no,
            restaurant_legal_name: &draft.restaurant_legal_name,
            lines: draft.lines.clone(),
            payments: draft.payments.clone(),
            total: draft.total,
            is_training: draft.is_training,
            rounding: draft.rounding,
            lang: draft.lang,
            operator: &draft.operator,
        });
        ticket.unpaid = draft.unpaid;
        ticket.original.clone_from(&draft.original);
        ticket
    }

    /// Create a fiscal ticket from a `SignResult` and order data.
    ///
    /// The text the FDM signed is printed as signed: line descriptions,
    /// payment methods, card brands and the operator go through
    /// [`crate::text::fdm_text`], the same folding as the request.
    pub fn from_sign_result(params: TicketParams<'_>) -> Self {
        let result = params.result;
        let lines: Vec<TicketLine> = params
            .lines
            .into_iter()
            .map(|line| TicketLine {
                description: fdm_text(&line.description),
                ..line
            })
            .collect();
        let payments: Vec<TicketPayment> = params
            .payments
            .into_iter()
            .map(|p| TicketPayment {
                method: fdm_text(&p.method),
                // A blank brand is left out of the request: none printed.
                brand: p.brand.as_deref().map(fdm_text).filter(|b| !b.is_empty()),
                ..p
            })
            .collect();
        let is_refund = !lines.is_empty() && lines.iter().all(|l| l.quantity < 0.0);

        let ticket_type_label =
            ticket_type_label(result.fdm_ref.event_label, params.lang).to_string();

        Self {
            restaurant_name: params.restaurant_name.to_string(),
            restaurant_address: params.restaurant_address.to_string(),
            restaurant_vat: params.restaurant_vat.to_string(),
            restaurant_est_no: params.restaurant_est_no.to_string(),
            restaurant_legal_name: if params.restaurant_legal_name.is_empty() {
                params.restaurant_name.to_string()
            } else {
                params.restaurant_legal_name.to_string()
            },
            pos_id: result.pos_id.clone(),
            pos_sw_version: params.identity.to_string(),
            terminal_id: result.terminal_id.clone().unwrap_or_default(),
            device_id: result.device_id.clone(),
            operator: fdm_text(params.operator),
            pos_datetime: result.pos_date_time.clone(),
            ticket_number: result.pos_fiscal_ticket_no,
            event_label: result.fdm_ref.event_label,
            is_training: params.is_training,
            lines,
            subtotal: params.total,
            total: match params.rounding {
                Some(r) => params.total + r,
                None => params.total,
            },
            vat_breakdown: result.vat_calc.clone().unwrap_or_default(),
            payments,
            rounding: params.rounding,
            fdm_ref: Some(result.fdm_ref.clone()),
            short_signature: result.short_signature.clone(),
            verification_url: result.verification_url.clone(),
            footer: result.footer.clone(),
            ticket_type_label,
            is_refund,
            lang: params.lang,
            original: None,
            original_of_original: None,
            copy_made_at: None,
            unpaid: false,
        }
    }

    /// The copy (event C) of this ticket, `self` being the original
    /// ticket rebuilt from its archive. The copy keeps every field of
    /// the original, its QR code included (a copy gets no new URL,
    /// §6.5), and adds the COPIE mention and the copy event's control
    /// data; the original's move under "Informations FDM d'origine"
    /// (POS description v2.2 §1.8, SPF example copy ticket of
    /// 2026-09-24).
    #[must_use]
    pub fn into_copy(mut self, copy: &SignResult) -> Self {
        self.original_of_original = self.original.take();
        let original_ref = self.fdm_ref.take();
        self.original = original_ref.map(|fdm_ref| OriginalControlData {
            fdm_ref,
            short_signature: self.short_signature.take(),
        });
        self.fdm_ref = Some(copy.fdm_ref.clone());
        self.short_signature.clone_from(&copy.short_signature);
        if let Some(url) = copy.verification_url.clone() {
            self.verification_url = Some(url);
        }
        if !copy.footer.is_empty() {
            self.footer.clone_from(&copy.footer);
        }
        self.copy_made_at = Some(copy.pos_date_time.clone());
        // Made in training mode, it is a training event (label T), whatever
        // it copies (§1.5).
        self.is_training |= copy.fdm_ref.event_label == EventLabel::T;
        self
    }

    /// This ticket with the control data of the event it refers to
    /// (the sale a refund reverses).
    #[must_use]
    pub fn with_original(mut self, original: OriginalControlData) -> Self {
        self.original = Some(original);
        self
    }

    /// Whether this is the copy of an earlier event.
    pub fn is_copy(&self) -> bool {
        self.copy_made_at.is_some()
    }

    /// Check whether this ticket needs the "not a valid VAT receipt"
    /// disclaimer mandated by the POS detailed description §1.3–1.8: every
    /// event but N, and a sale copied in training mode.
    pub fn needs_invalid_disclaimer(&self) -> bool {
        self.is_training || !matches!(self.event_label, EventLabel::N)
    }

    /// The spec-mandated bottom mention for non-N tickets, in the
    /// ticket's language.
    pub fn invalid_disclaimer(&self) -> &'static str {
        invalid_disclaimer(self.lang)
    }
}

/// The payment rows and cash rounding printed on the ticket of a
/// signed sale, rebuilt from the `financials` of its archived request
/// the way the checkout prints them: one row per payment line, and the
/// rounding total (its own line, FAQ Q403).
pub fn printed_payments(request: &serde_json::Value) -> (Vec<TicketPayment>, Option<f64>) {
    let cents = crate::report_totals::cents;
    let financials = request["financials"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let payments = financials
        .iter()
        .filter(|f| f["amountType"] == "PAYMENT")
        .map(|f| TicketPayment {
            method: printed_method(f),
            amount: pos_core::money::eur(cents(&f["amount"])),
            // The provider of a card line, or of any line a terminal
            // took (`AUTOMATIC`, such as a meal-voucher card), is the
            // brand it gave.
            brand: Some(&f)
                .filter(|f| {
                    f["type"].as_str().is_some_and(|t| t.starts_with("CARD"))
                        || f["inputMethod"] == "AUTOMATIC"
                })
                .and_then(|f| f["provider"].as_str())
                .filter(|b| !b.trim().is_empty())
                .map(str::to_string),
        })
        .collect();
    let rounding: i64 = financials
        .iter()
        .filter(|f| f["amountType"] == "ROUNDING")
        .map(|f| cents(&f["amount"]))
        .sum();
    (
        payments,
        (rounding != 0).then(|| pos_core::money::eur(rounding)),
    )
}

/// The article rows of the ticket of an archived request, from what was
/// signed and nothing else: each line of its `transaction`, then the
/// line's public price changes, as `price_change::ticket_lines` writes
/// them. `None` when the request has no transaction or an amount in it
/// cannot be read: a paper is never printed with a row missing.
pub fn signed_ticket_lines(request: &serde_json::Value) -> Option<Vec<TicketLine>> {
    use pos_core::money::{cents_of, eur};
    let text = |v: &serde_json::Value| v.as_str().map(str::to_string);

    let mut rows = Vec::new();
    for line in request["transaction"]["transactionLines"].as_array()? {
        let product = &line["mainProduct"];
        let quantity = product["quantity"].as_f64()?;
        let vats = product["vats"].as_array()?;
        let mut total = 0;
        for vat in vats {
            total += cents_of(&vat["price"])?;
        }
        let vat_code = text(&vats.first()?["label"])?;
        rows.push(TicketLine {
            quantity,
            description: text(&product["productName"])?,
            unit_price: eur(cents_of(&product["unitPrice"])?),
            total: eur(total),
            vat_code,
            weighed: product["quantityType"] == "KILOGRAM",
        });
        // A change row takes the sign of its line (`price_change::ticket_rows`).
        let (sign, one) = if quantity < 0.0 { (-1, -1.0) } else { (1, 1.0) };
        for vat in vats {
            for change in vat["priceChanges"].as_array().into_iter().flatten() {
                if change["type"] != "PUBLIC" {
                    continue;
                }
                let amount = cents_of(&change["amount"])?;
                rows.push(TicketLine {
                    quantity: one,
                    description: text(&change["name"])?,
                    unit_price: eur(amount * sign),
                    total: eur(amount),
                    vat_code: text(&vat["label"])?,
                    weighed: false,
                });
            }
        }
    }
    Some(rows)
}

/// True for a sale closed without payment: an archived sale request
/// whose `financials` is empty while something was sold.
pub fn is_unpaid_sale(request: &serde_json::Value) -> bool {
    request["financials"]
        .as_array()
        .is_some_and(std::vec::Vec::is_empty)
        && request["transaction"]["transactionTotal"]
            .as_f64()
            .is_some_and(|t| t != 0.0)
}

/// The payment name a ticket prints for a `financials` line, from its
/// type: the printer translates "Cash", "Card" and "Meal voucher".
fn printed_method(line: &serde_json::Value) -> String {
    match line["type"].as_str().unwrap_or("") {
        "CASH" => "Cash".to_string(),
        "CHEQUE_MEAL" => "Meal voucher".to_string(),
        "VOUCHER_STORE" => "Gift voucher".to_string(),
        t if t.starts_with("CARD") => "Card".to_string(),
        _ => line["name"].as_str().unwrap_or("-").to_string(),
    }
}

/// Spec-mandated bottom mention for every printed non-N event
/// (POS detailed description v2.2, §1.3–1.8 and the ticket-content
/// table of the certification manual §VI). The French wording is the
/// law's: AM of 29 April 2024, art. 38.
pub fn invalid_disclaimer(lang: ReceiptLanguage) -> &'static str {
    match lang {
        ReceiptLanguage::Fr => "CECI N'EST PAS UN TICKET DE CAISSE T.V.A. VALABLE",
        ReceiptLanguage::Nl => "DIT IS GEEN GELDIG BTW-KASTICKET",
        ReceiptLanguage::De => "DIES IST KEIN GUELTIGER MWST.-KASSENZETTEL",
    }
}

/// Header label ("dénomination complète", cert manual §VI element I)
/// per event type and language. The French VAT ticket title is the
/// law's: « TICKET DE CAISSE T.V.A. » (AR of 30 December 2009 art. 2,
/// AM of 29 April 2024 art. 20 a). A refund is a VAT ticket: its
/// REMBOURSEMENT mention is printed under this title (SPF example
/// refund ticket of 2026-09-24).
pub fn ticket_type_label(label: EventLabel, lang: ReceiptLanguage) -> &'static str {
    use EventLabel::*;
    use ReceiptLanguage::*;
    match (label, lang) {
        (N, Fr) => "TICKET DE CAISSE T.V.A.",
        (N, Nl) => "BTW-KASTICKET",
        (N, De) => "MWST.-KASSENZETTEL",
        // "PRO FORMA" and "TRAINING" are the literal mentions used by
        // the spec in all three language versions.
        (P, _) => "PRO FORMA",
        (T, _) => "TRAINING",
        (C, Fr) => "COPIE",
        (C, Nl | De) => "KOPIE",
        (I, Fr) => "FACTURE",
        (I, Nl) => "FACTUUR",
        (I, De) => "RECHNUNG",
        (F, Fr) => "FINANCIER",
        (F, Nl) => "FINANCIEEL",
        (F, De) => "FINANZBEWEGUNG",
        (S, Fr) => "SOCIAL",
        (S, Nl) => "SOCIAAL",
        (S, De) => "SOZIAL",
        (R, Fr | Nl) => "RAPPORT",
        (R, De) => "BERICHT",
    }
}

/// Belgian 5-cent cash rounding. Returns the rounding delta in cents.
/// Rules: round to nearest 5 centimes.
/// - 0,5 → no change
/// - 1,2 → round down (negative delta)
/// - 3,4 → round up (positive delta)
/// - 6,7 → round down
/// - 8,9 → round up
/// - an amount below 5 cents is never rounded (POS description v2.2 ch. 7)
///
/// A negative amount (a cash refund) rounds like its opposite: -3,04
/// is paid out as -3,05, a delta of -1 (SPF refund ticket example).
pub fn round_to_5_cents(total_cents: i64) -> i64 {
    if total_cents < 0 {
        return -round_to_5_cents(-total_cents);
    }
    if total_cents < 5 {
        return 0;
    }
    let remainder = total_cents % 5;
    if remainder == 0 {
        0
    } else if remainder <= 2 {
        -remainder
    } else {
        5 - remainder
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn printed_payments_keep_the_rounding_apart() {
        let request = json!({"financials": [
            {"id": "1", "type": "CASH", "amountType": "PAYMENT", "amount": 6.08},
            {"id": "1", "type": "CASH", "amountType": "ROUNDING", "amount": 0.02},
        ]});
        let (payments, rounding) = printed_payments(&request);
        assert_eq!(payments.len(), 1);
        assert_eq!(payments[0].method, "Cash");
        assert_eq!(payments[0].amount, 6.08);
        assert_eq!(rounding, Some(0.02));
    }

    #[test]
    fn printed_payments_of_a_card_sale_have_no_rounding() {
        let request = json!({"financials": [
            {"id": "2", "type": "CARD_DEBIT", "amountType": "PAYMENT", "amount": 12.5},
        ]});
        let (payments, rounding) = printed_payments(&request);
        assert_eq!(payments[0].method, "Card");
        assert_eq!(payments[0].amount, 12.5);
        assert_eq!(rounding, None);
    }

    #[test]
    fn a_copy_of_a_terminal_card_sale_prints_the_brand_too() {
        let request = json!({"financials": [
            {"id": "2", "name": "Card", "type": "CARD_DEBIT", "provider": "Bancontact",
             "inputMethod": "AUTOMATIC", "amountType": "PAYMENT", "amount": 12.5},
            {"id": "6", "name": "Credit card", "type": "CARD_CREDIT", "provider": "Visa",
             "inputMethod": "AUTOMATIC", "amountType": "PAYMENT", "amount": 3.0},
            {"id": "7", "name": "Card (type unknown)", "type": "CARD_UNKNOWN",
             "inputMethod": "AUTOMATIC", "amountType": "PAYMENT", "amount": 1.0},
            {"id": "3", "type": "CHEQUE_MEAL", "provider": "Edenred",
             "amountType": "PAYMENT", "amount": 2.0},
        ]});
        let (payments, _) = printed_payments(&request);
        let brands: Vec<_> = payments.iter().map(|p| p.brand.as_deref()).collect();
        assert_eq!(brands, [Some("Bancontact"), Some("Visa"), None, None]);
        assert_eq!(payments[1].method, "Card");
    }

    #[test]
    fn a_copy_of_a_terminal_meal_voucher_prints_the_brand_like_the_original() {
        let request = json!({"financials": [
            {"id": "3", "name": "Meal voucher", "type": "CHEQUE_MEAL", "provider": "Edenred",
             "inputMethod": "AUTOMATIC", "reference": "T1", "amountType": "PAYMENT", "amount": 9.0},
            {"id": "3", "name": "Meal voucher", "type": "CHEQUE_MEAL",
             "inputMethod": "MANUAL", "amountType": "PAYMENT", "amount": 4.0},
        ]});
        let (payments, _) = printed_payments(&request);
        assert_eq!(payments[0].method, "Meal voucher");
        assert_eq!(payments[0].brand.as_deref(), Some("Edenred"));
        assert_eq!(payments[1].brand, None);
    }

    #[test]
    fn signed_lines_carry_the_options_and_every_public_change() {
        let request = |price: serde_json::Value| {
            serde_json::json!({ "transaction": { "transactionLines": [{
                "mainProduct": {
                    "productName": "California roll (sans Avocat, 2x Cheese)",
                    "quantity": 2.0, "quantityType": "PIECE", "unitPrice": 10.5,
                    "vats": [{ "label": "C", "price": price, "priceChanges": [
                        { "name": "Promo ete", "type": "PUBLIC", "amount": -1.75 },
                        { "name": "Recalcul", "type": "INTERNAL", "amount": -0.01 },
                    ] }],
                },
                "lineTotal": 19.25,
            }] } })
        };
        let rows = signed_ticket_lines(&request(serde_json::json!(21.0))).unwrap();
        let shown: Vec<_> = rows
            .iter()
            .map(|r| (r.description.as_str(), r.unit_price, r.total))
            .collect();
        assert_eq!(
            shown,
            [
                ("California roll (sans Avocat, 2x Cheese)", 10.5, 21.0),
                ("Promo ete", -1.75, -1.75),
            ]
        );
        assert!(signed_ticket_lines(&request(serde_json::json!("21"))).is_none());
        assert!(signed_ticket_lines(&serde_json::json!({ "financials": [] })).is_none());
    }

    #[test]
    fn an_unpaid_sale_has_no_payment_line_and_something_sold() {
        let sale = |financials: serde_json::Value, total: f64| {
            serde_json::json!({
                "transaction": { "transactionTotal": total },
                "financials": financials,
            })
        };
        assert!(is_unpaid_sale(&sale(serde_json::json!([]), 58.0)));
        let cash = serde_json::json!([{ "type": "CASH", "amountType": "PAYMENT", "amount": 58.0 }]);
        assert!(!is_unpaid_sale(&sale(cash, 58.0)));
        assert!(!is_unpaid_sale(&sale(serde_json::json!([]), 0.0)));
        assert!(!is_unpaid_sale(&serde_json::json!({ "reportType": "X" })));
    }

    #[test]
    fn printed_payments_of_a_split_sale_keep_each_method() {
        let request = json!({"financials": [
            {"id": "3", "name": "Meal voucher", "type": "CHEQUE_MEAL", "amountType": "PAYMENT", "amount": 3.13},
            {"id": "2", "name": "Card", "type": "CARD_DEBIT", "amountType": "PAYMENT", "amount": 3.97},
            {"id": "1", "name": "Cash", "type": "CASH", "amountType": "PAYMENT", "amount": 7.76},
            {"id": "1", "name": "Cash", "type": "CASH", "amountType": "ROUNDING", "amount": -0.01},
        ]});
        let (payments, rounding) = printed_payments(&request);
        let rows: Vec<_> = payments
            .iter()
            .map(|p| (p.method.as_str(), p.amount))
            .collect();
        assert_eq!(
            rows,
            [("Meal voucher", 3.13), ("Card", 3.97), ("Cash", 7.76)]
        );
        assert_eq!(rounding, Some(-0.01));
    }

    #[test]
    fn printed_payments_of_an_order_are_empty() {
        assert!(printed_payments(&json!({})).0.is_empty());
    }

    use super::*;
    use crate::response::{FdmReference, SignResult};
    use crate::types::{EventLabel, EventOperation};

    fn mock_sign_result(event_label: EventLabel) -> SignResult {
        SignResult {
            pos_id: "CFOD0061234567".to_string(),
            pos_fiscal_ticket_no: 1,
            pos_date_time: "2026-04-12T19:30:00+02:00".to_string(),
            terminal_id: Some("POS1".to_string()),
            device_id: "DEV001".to_string(),
            event_operation: EventOperation::Sale,
            fdm_ref: FdmReference {
                fdm_id: "FDM001".to_string(),
                fdm_date_time: "2026-04-12T19:30:01+02:00".to_string(),
                event_label,
                event_counter: 1,
                total_counter: 1,
            },
            fdm_sw_version: "1.0".to_string(),
            digital_signature: "AAAA".to_string(),
            short_signature: Some("abc123".to_string()),
            verification_url: Some(
                "https://www.gs2.be/12345678901234567890123456789012345678".to_string(),
            ),
            vat_calc: None,
            buffer_capacity_used: 0.01,
            warnings: None,
            informations: None,
            footer: vec!["www.minfin.fgov.be".to_string()],
        }
    }

    fn ident() -> crate::identity::SoftwareIdentity {
        crate::identity::SoftwareIdentity::new("pili-pos/1.0.0").unwrap()
    }

    // ── Ticket construction ────────────────────────────────────

    #[test]
    fn a_ticket_carries_the_identity_it_is_built_with() {
        let result = mock_sign_result(EventLabel::N);
        let other = crate::identity::SoftwareIdentity::new("other-pos/9.9.9").unwrap();
        let draft = TicketDraft::new(
            &pos_core::config::PosConfig::default(),
            vec![],
            vec![],
            0.0,
            "Test",
        );
        assert_eq!(
            FiscalTicket::from_draft(&draft, &result, &other).pos_sw_version,
            "other-pos/9.9.9"
        );
        assert_eq!(
            FiscalTicket::from_draft(&draft, &result, &ident()).pos_sw_version,
            "pili-pos/1.0.0"
        );
    }

    #[test]
    fn normal_sale_label() {
        let result = mock_sign_result(EventLabel::N);
        let ticket = FiscalTicket::from_sign_result(TicketParams {
            identity: &ident(),
            result: &result,
            restaurant_name: "Tokyo Sushi Bar",
            restaurant_address: "Rue Test 1",
            restaurant_vat: "BE0499999960",
            restaurant_est_no: "",
            restaurant_legal_name: "",
            lines: vec![TicketLine {
                quantity: 1.0,
                description: "Test".into(),
                unit_price: 10.0,
                total: 10.0,
                vat_code: "B".into(),
                weighed: false,
            }],
            payments: vec![TicketPayment {
                method: "Cash".into(),
                amount: 10.0,
                brand: None,
            }],
            total: 10.0,
            is_training: false,
            rounding: None,
            lang: ReceiptLanguage::default(),
            operator: "Test",
        });
        assert_eq!(ticket.ticket_type_label, "TICKET DE CAISSE T.V.A.");
        assert!(!ticket.is_refund);
        assert!(!ticket.needs_invalid_disclaimer());
    }

    #[test]
    fn the_refund_of_a_discounted_sale_is_still_a_refund() {
        use crate::price_change::{LineChange, LineChanges, ticket_lines};
        use crate::types::{PriceChangeScope, PriceChangeType};
        let line = pos_core::order::OrderLine {
            id: 1,
            order_id: 1,
            menu_item_id: 5,
            quantity: -2,
            unit_price_cents: 500,
            vat_code: pos_core::vat::VatCode::B,
            name: "Maki".into(),
            modifiers_json: None,
            created_at: chrono::Utc::now(),
            department_id: "1".into(),
            department_name: "Food".into(),
            weight_grams: None,
            weighed_amount_cents: None,
        };
        let discount = LineChange {
            grouping_id: 1,
            id: "TILL-DISCOUNT".into(),
            name: "Remise".into(),
            scope: PriceChangeScope::Event,
            change_type: PriceChangeType::Public,
            amount_cents: -100,
        };
        let changes = LineChanges::from([(1, vec![discount.negated()])]);
        let result = mock_sign_result(EventLabel::N);
        let ticket = FiscalTicket::from_sign_result(TicketParams {
            identity: &ident(),
            result: &result,
            restaurant_name: "Test",
            restaurant_address: "",
            restaurant_vat: "",
            restaurant_est_no: "",
            restaurant_legal_name: "",
            lines: ticket_lines(&[line], &changes),
            payments: vec![],
            total: -9.0,
            is_training: false,
            rounding: None,
            lang: ReceiptLanguage::default(),
            operator: "Test",
        });
        assert_eq!(ticket.lines.len(), 2);
        assert!(ticket.is_refund, "REMBOURSEMENT is printed");
    }

    #[test]
    fn refund_detected_when_all_negative() {
        let result = mock_sign_result(EventLabel::N);
        let ticket = FiscalTicket::from_sign_result(TicketParams {
            identity: &ident(),
            result: &result,
            restaurant_name: "Test",
            restaurant_address: "",
            restaurant_vat: "",
            restaurant_est_no: "",
            restaurant_legal_name: "",
            lines: vec![TicketLine {
                quantity: -2.0,
                description: "Refund item".into(),
                unit_price: 5.0,
                total: -10.0,
                vat_code: "B".into(),
                weighed: false,
            }],
            payments: vec![],
            total: -10.0,
            is_training: false,
            rounding: None,
            lang: ReceiptLanguage::default(),
            operator: "Test",
        });
        assert!(ticket.is_refund);
        // A refund is a VAT ticket; REMBOURSEMENT is printed under it.
        assert_eq!(ticket.ticket_type_label, "TICKET DE CAISSE T.V.A.");
    }

    #[test]
    fn training_label() {
        let result = mock_sign_result(EventLabel::T);
        let ticket = FiscalTicket::from_sign_result(TicketParams {
            identity: &ident(),
            result: &result,
            restaurant_name: "Test",
            restaurant_address: "",
            restaurant_vat: "",
            restaurant_est_no: "",
            restaurant_legal_name: "",
            lines: vec![],
            payments: vec![],
            total: 0.0,
            is_training: true,
            rounding: None,
            lang: ReceiptLanguage::default(),
            operator: "Test",
        });
        assert_eq!(ticket.ticket_type_label, "TRAINING");
        assert!(ticket.is_training);
        assert!(ticket.needs_invalid_disclaimer());
    }

    /// The two times of a ticket and its copy stay apart: the POS's time of
    /// the sale, the FDM's, and the time the copy was made.
    #[test]
    fn a_ticket_and_its_copy_each_keep_their_own_time() {
        let result = mock_sign_result(EventLabel::N);
        let ticket = FiscalTicket::from_sign_result(TicketParams {
            identity: &ident(),
            result: &result,
            restaurant_name: "Test",
            restaurant_address: "",
            restaurant_vat: "",
            restaurant_est_no: "",
            restaurant_legal_name: "",
            lines: vec![],
            payments: vec![],
            total: 0.0,
            is_training: false,
            rounding: None,
            lang: ReceiptLanguage::default(),
            operator: "Test",
        });
        assert!(!ticket.is_training);
        assert_eq!(ticket.pos_datetime, "2026-04-12T19:30:00+02:00");
        assert_eq!(
            ticket.fdm_ref.as_ref().unwrap().fdm_date_time,
            "2026-04-12T19:30:01+02:00"
        );

        let mut copied = mock_sign_result(EventLabel::C);
        copied.pos_date_time = "2026-04-13T10:00:00+02:00".into();
        let copy = ticket.into_copy(&copied);
        assert_eq!(copy.pos_datetime, "2026-04-12T19:30:00+02:00");
        assert_eq!(
            copy.copy_made_at.as_deref(),
            Some("2026-04-13T10:00:00+02:00")
        );
    }

    #[test]
    fn pro_forma_needs_disclaimer() {
        let result = mock_sign_result(EventLabel::P);
        let ticket = FiscalTicket::from_sign_result(TicketParams {
            identity: &ident(),
            result: &result,
            restaurant_name: "Test",
            restaurant_address: "",
            restaurant_vat: "",
            restaurant_est_no: "",
            restaurant_legal_name: "",
            lines: vec![],
            payments: vec![],
            total: 0.0,
            is_training: false,
            rounding: None,
            lang: ReceiptLanguage::default(),
            operator: "Test",
        });
        assert_eq!(ticket.ticket_type_label, "PRO FORMA");
        assert!(ticket.needs_invalid_disclaimer());
    }

    #[test]
    fn copy_label_and_disclaimer() {
        let result = mock_sign_result(EventLabel::C);
        let ticket = FiscalTicket::from_sign_result(TicketParams {
            identity: &ident(),
            result: &result,
            restaurant_name: "Test",
            restaurant_address: "",
            restaurant_vat: "",
            restaurant_est_no: "",
            restaurant_legal_name: "",
            lines: vec![],
            payments: vec![],
            total: 0.0,
            is_training: false,
            rounding: None,
            lang: ReceiptLanguage::default(),
            operator: "Test",
        });
        assert_eq!(ticket.ticket_type_label, "COPIE");
        assert!(ticket.needs_invalid_disclaimer());
    }

    #[test]
    fn fdm_data_populated() {
        let result = mock_sign_result(EventLabel::N);
        let ticket = FiscalTicket::from_sign_result(TicketParams {
            identity: &ident(),
            result: &result,
            restaurant_name: "Test",
            restaurant_address: "",
            restaurant_vat: "",
            restaurant_est_no: "",
            restaurant_legal_name: "",
            lines: vec![],
            payments: vec![],
            total: 0.0,
            is_training: false,
            rounding: None,
            lang: ReceiptLanguage::default(),
            operator: "Test",
        });
        assert!(ticket.fdm_ref.is_some());
        assert_eq!(ticket.fdm_ref.unwrap().fdm_id, "FDM001");
        assert_eq!(ticket.short_signature, Some("abc123".to_string()));
        assert!(ticket.verification_url.is_some());
        assert_eq!(ticket.footer, vec!["www.minfin.fgov.be"]);
    }

    // ── Rounding ───────────────────────────────────────────────

    #[test]
    fn rounding_applied_to_total() {
        let result = mock_sign_result(EventLabel::N);
        let ticket = FiscalTicket::from_sign_result(TicketParams {
            identity: &ident(),
            result: &result,
            restaurant_name: "Test",
            restaurant_address: "",
            restaurant_vat: "",
            restaurant_est_no: "",
            restaurant_legal_name: "",
            lines: vec![TicketLine {
                quantity: 1.0,
                description: "Item".into(),
                unit_price: 12.53,
                total: 12.53,
                vat_code: "B".into(),
                weighed: false,
            }],
            payments: vec![TicketPayment {
                method: "Cash".into(),
                amount: 12.55,
                brand: None,
            }],
            total: 12.53,
            is_training: false,
            rounding: Some(0.02),
            lang: ReceiptLanguage::default(),
            operator: "Test",
        });
        assert_eq!(ticket.subtotal, 12.53);
        assert!((ticket.total - 12.55).abs() < 0.001);
        assert_eq!(ticket.rounding, Some(0.02));
    }

    #[test]
    fn no_rounding_for_card() {
        let result = mock_sign_result(EventLabel::N);
        let ticket = FiscalTicket::from_sign_result(TicketParams {
            identity: &ident(),
            result: &result,
            restaurant_name: "Test",
            restaurant_address: "",
            restaurant_vat: "",
            restaurant_est_no: "",
            restaurant_legal_name: "",
            lines: vec![],
            payments: vec![],
            total: 12.53,
            is_training: false,
            rounding: None,
            lang: ReceiptLanguage::default(),
            operator: "Test",
        });
        assert_eq!(ticket.subtotal, 12.53);
        assert_eq!(ticket.total, 12.53);
        assert!(ticket.rounding.is_none());
    }

    // ── Belgian 5-cent rounding function ───────────────────────

    #[test]
    fn round_exact_multiples_of_5() {
        assert_eq!(round_to_5_cents(1000), 0); // 10.00
        assert_eq!(round_to_5_cents(1005), 0); // 10.05
        assert_eq!(round_to_5_cents(1250), 0); // 12.50
        assert_eq!(round_to_5_cents(2500), 0); // 25.00
    }

    #[test]
    fn round_down_1_and_2() {
        assert_eq!(round_to_5_cents(1001), -1); // 10.01 → 10.00
        assert_eq!(round_to_5_cents(1002), -2); // 10.02 → 10.00
        assert_eq!(round_to_5_cents(1251), -1); // 12.51 → 12.50
        assert_eq!(round_to_5_cents(1252), -2); // 12.52 → 12.50
    }

    #[test]
    fn round_up_3_and_4() {
        assert_eq!(round_to_5_cents(1003), 2); // 10.03 → 10.05
        assert_eq!(round_to_5_cents(1004), 1); // 10.04 → 10.05
        assert_eq!(round_to_5_cents(1253), 2); // 12.53 → 12.55
        assert_eq!(round_to_5_cents(1254), 1); // 12.54 → 12.55
    }

    #[test]
    fn round_down_6_and_7() {
        assert_eq!(round_to_5_cents(1006), -1); // 10.06 → 10.05
        assert_eq!(round_to_5_cents(1007), -2); // 10.07 → 10.05
    }

    #[test]
    fn round_up_8_and_9() {
        assert_eq!(round_to_5_cents(1008), 2); // 10.08 → 10.10
        assert_eq!(round_to_5_cents(1009), 1); // 10.09 → 10.10
    }

    #[test]
    fn below_5_cents_is_never_rounded() {
        for cents in -4..=4 {
            assert_eq!(round_to_5_cents(cents), 0, "{cents}");
        }
        assert_eq!(round_to_5_cents(6), -1);
        assert_eq!(round_to_5_cents(8), 2);
    }

    #[test]
    fn rounding_never_exceeds_2_cents() {
        // Belgian law: max rounding is ±2 centimes
        for cents in 0..10000 {
            let delta = round_to_5_cents(cents);
            assert!(delta.abs() <= 2, "cents={cents}, delta={delta}");
        }
    }

    #[test]
    fn a_negative_amount_rounds_like_its_opposite() {
        assert_eq!(round_to_5_cents(-304), -1); // -3.04 → -3.05
        assert_eq!(round_to_5_cents(-1152), 2); // -11.52 → -11.50
        assert_eq!(round_to_5_cents(-1500), 0);
        for cents in 1..10000 {
            assert_eq!(round_to_5_cents(-cents), -round_to_5_cents(cents));
        }
    }
}
