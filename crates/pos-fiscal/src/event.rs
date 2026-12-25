use chrono::Utc;

use crate::identity::SoftwareIdentity;
use crate::inputs::{
    CommonFields, CopyInput, CostCenterChangeInput, CostCenterInput, FdmDeviceInput,
    FdmReferenceInput, InvoiceInput, OrderInput, PaymentCorrectionInput, PaymentLineInput,
    PosDeviceInput, PreBillInput, ProductInput, ReportTurnoverXInput, ReportTurnoverZInput,
    ReportUserXInput, ReportUserZInput, SaleInput, TransactionInput, TransactionLineInput,
    TransferInput, TransferItemInput, TurnoverInput, UserItemInput, VatInput, WorkInOutInput,
};
use crate::payment::{Settlement, TerminalCard, payment_line_identity};
use crate::response::FdmReference;
use crate::types::{
    CostCenterType, InputMethod, Language, NegQuantityReason, PaymentLineType, PaymentType,
    QuantityType, TicketMedium, TransactionLineType, VatLabel,
};
use pos_core::config::PosConfig;
use pos_core::order::{Order, OrderLine};
use pos_core::vat::VatCode;

// ── Common Fields ──────────────────────────────────────────────

/// The booking period an event belongs to (POS spec v2.2 §2.2.2): its
/// id, and the booking date the period opened on (`YYYY-MM-DD`). Every
/// event of a period carries the same date, even after midnight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Booking {
    pub period_id: String,
    pub date: String,
}

/// Belgian local time, whatever the system time zone.
pub fn now_in_belgium() -> chrono::DateTime<chrono_tz::Tz> {
    Utc::now().with_timezone(&chrono_tz::Europe::Brussels)
}

/// A date-time of the FDM as a ticket or a report prints it: the same
/// instant in Belgian time. The FDM always answers in UTC (POS
/// description v2.2, `fdmDateTime`), and the SPF's example tickets and Z
/// report of September 2026 print it in local time, beside the POS time.
/// The offset stays, so the printed time can still be compared with the
/// archived one. A text that is no RFC 3339 date-time is left as it is.
pub fn fdm_time_in_belgium(fdm_date_time: &str) -> String {
    let Ok(at) = chrono::DateTime::parse_from_rfc3339(fdm_date_time) else {
        return fdm_date_time.to_string();
    };
    // `AutoSi` keeps the FDM's own precision.
    at.with_timezone(&chrono_tz::Europe::Brussels)
        .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, false)
}

/// A date-time as the FDM takes it (`posDateTime`, POS description
/// v2.2): RFC 3339 in Brussels time, with the offset of that instant
/// (+01:00 in winter, +02:00 in summer) and milliseconds, like the
/// spec's example `2022-11-03T15:01:25.123+01:00` and the official
/// fixtures. A finer fraction (chrono's default: micro- or
/// nanoseconds) is refused by a certified FDM.
pub fn belgian_timestamp(at: chrono::DateTime<Utc>) -> String {
    at.with_timezone(&chrono_tz::Europe::Brussels)
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, false)
}

/// Now, as the FDM takes it (see [`belgian_timestamp`]).
pub fn fdm_now() -> String {
    belgian_timestamp(Utc::now())
}

/// Build common fields shared by all FDM mutations. `ticket_medium`
/// states what the POS does with the event: `None` when nothing is
/// printed (drawer, money in/out, staff presence). `identity` is the
/// `posSwVersion` of the terminal.
pub fn build_common_fields(
    config: &PosConfig,
    identity: &SoftwareIdentity,
    ticket_number: i64,
    employee_insz: &str,
    booking: &Booking,
    ticket_medium: TicketMedium,
) -> CommonFields {
    CommonFields {
        language: fiscal_language(&config.language),
        vat_no: config.restaurant_vat.clone(),
        est_no: config.restaurant_est_no.clone(),
        pos_id: config.pos_id.clone(),
        pos_fiscal_ticket_no: ticket_number,
        pos_date_time: fdm_now(),
        pos_sw_version: identity.to_string(),
        terminal_id: Some(config.terminal_id.clone()),
        device_id: config.device_id.clone(),
        booking_period_id: booking.period_id.clone(),
        booking_date: booking.date.clone(),
        ticket_medium,
        employee_id: employee_insz.to_string(),
    }
}

/// FDM `language`: the national language of the establishment's
/// linguistic region (`pos.json::language`, restricted to FR/NL/DE).
fn fiscal_language(code: &str) -> Language {
    match crate::ticket::ReceiptLanguage::from_code(code) {
        crate::ticket::ReceiptLanguage::Fr => Language::Fr,
        crate::ticket::ReceiptLanguage::Nl => Language::Nl,
        crate::ticket::ReceiptLanguage::De => Language::De,
    }
}

/// Convert pos-core `VatCode` to fiscal `VatLabel`.
pub fn vat_code_to_label(code: VatCode) -> VatLabel {
    match code {
        VatCode::A => VatLabel::A,
        VatCode::B => VatLabel::B,
        VatCode::C => VatLabel::C,
        VatCode::D => VatLabel::D,
        VatCode::X => VatLabel::X,
    }
}

use pos_core::money::eur;

/// Build transaction lines (shared by Sale, Order, `PreBill`). Negative
/// lines carry `neg_reason`: REFUND on refunds, CORRECTION when an
/// entry is corrected before the sale is closed.
fn build_transaction(lines: &[OrderLine], neg_reason: NegQuantityReason) -> TransactionInput {
    let transaction_lines: Vec<TransactionLineInput> = lines
        .iter()
        .map(|line| {
            // Amounts are computed in cents and converted once: a
            // product of floats (1.10 x 3 = 3.3000000000000003) is not
            // the multiple of 0.01 the FDM requires (POS spec v2.2).
            let unit_price = eur(line.unit_price_cents);
            let line_total = eur(line.line_total());
            let vat_label = vat_code_to_label(line.vat_code);

            TransactionLineInput {
                line_type: TransactionLineType::SingleProduct,
                main_product: ProductInput {
                    gtin: None,
                    product_id: line.menu_item_id.to_string(),
                    product_name: product_name(line),
                    department_id: line.department_id.clone(),
                    department_name: crate::text::or_if_blank(
                        &line.department_name,
                        &line.department_id,
                    )
                    .to_string(),
                    quantity: line.fiscal_quantity(),
                    quantity_type: if line.is_weighed() {
                        QuantityType::Kilogram
                    } else {
                        QuantityType::Piece
                    },
                    neg_quantity_reason: (line.quantity < 0).then_some(neg_reason),
                    unit_price,
                    vats: vec![VatInput {
                        label: vat_label,
                        price: line_total,
                        price_changes: None,
                    }],
                },
                sub_products: None,
                cost_center: None,
                line_total,
            }
        })
        .collect();

    let transaction_total = eur(lines
        .iter()
        .fold(0_i64, |sum, l| sum.saturating_add(l.line_total())));

    TransactionInput {
        transaction_lines,
        transaction_total,
    }
}

/// The `productName` of `line`, also printed on its ticket row: its name,
/// or its product id when nothing of the name is left once folded (the
/// FDM refuses an empty name).
pub fn product_name(line: &OrderLine) -> String {
    let id = line.menu_item_id.to_string();
    crate::text::or_if_blank(&line.name, &id).to_string()
}

/// The transaction of `lines` with the journal's default reason, for
/// the unit tests of the modules that adjust it.
#[cfg(test)]
pub(crate) fn build_transaction_for_tests(lines: &[OrderLine]) -> TransactionInput {
    build_transaction(lines, NegQuantityReason::Correction)
}

/// The `reference` that ties together every event of one order (its P
/// orders, pre-bills and the final N): stable for the order's lifetime.
pub fn order_reference(order: &Order) -> String {
    format!("O{}", order.id)
}

/// The cost center of a takeaway paid on collection: the number the customer
/// gives ("E-61") under the order's reference, the same on its P events and
/// on the N of its sale. `OTHER` is the type the POS description v2.2 gives
/// for "every other way" the POS parks an order.
pub fn build_pickup_cost_center(order: &Order, label: &str) -> CostCenterInput {
    CostCenterInput {
        id: label.to_string(),
        cost_center_type: CostCenterType::Other,
        reference: order_reference(order),
        cost_center: None,
    }
}

/// The cost center of one bill of a split table: the table itself, under the
/// reference of the order its lines were registered with (`table_order_id`),
/// as the table's other bills (Advanced Set `UC4103bis`).
pub fn build_split_cost_center(table_number: i32, table_order_id: i64) -> CostCenterInput {
    build_table_cost_center(table_number, &format!("O{table_order_id}"))
}

/// Build a `CostCenterInput` for a table.
fn build_table_cost_center(table_number: i32, reference: &str) -> CostCenterInput {
    CostCenterInput {
        id: format!("T{table_number:02}"),
        cost_center_type: CostCenterType::Table,
        reference: reference.to_string(),
        cost_center: None,
    }
}

// ── Event N - Sale ─────────────────────────────────────────────

/// Build a `SaleInput` from an order + its entries + payment info.
/// `lines` is the order's journal (additions and corrections in
/// chronological order, POS description v2.2 §2). For refunds, pass
/// `original_fdm_ref` referencing the original ticket.
///
/// `payment_amount_cents` is the amount of the sale itself; a cash
/// rounding (`rounding_cents`, 0 for none) goes on its own `ROUNDING`
/// line of the same payment method, never into the payment amount
/// (producers FAQ Q403, Advanced Set UC201).
// The argument list mirrors the spec-mandated SaleInput composition;
// grouping them into an ad-hoc struct would just move the same fields.
#[expect(
    clippy::too_many_arguments,
    reason = "the builder takes the spec's inputs (config, identity, order, lines, booking date, ...) as distinct arguments; a bag struct would only move them"
)]
pub fn build_sale_input(
    config: &PosConfig,
    identity: &SoftwareIdentity,
    order: &Order,
    lines: &[OrderLine],
    ticket_number: i64,
    booking: &Booking,
    payment_type: PaymentType,
    payment_amount_cents: i64,
    rounding_cents: i64,
    original_fdm_ref: Option<&FdmReference>,
) -> SaleInput {
    let common = build_common_fields(
        config,
        identity,
        ticket_number,
        &order.user_insz,
        booking,
        TicketMedium::Paper,
    );
    let neg_reason = if original_fdm_ref.is_some() {
        NegQuantityReason::Refund
    } else {
        NegQuantityReason::Correction
    };
    let transaction = build_transaction(lines, neg_reason);

    let cost_center = order
        .table_number
        .map(|t| build_table_cost_center(t, &order_reference(order)));

    let (id, name) = payment_line_identity(payment_type);
    let financials = financial_lines(
        &[PaymentSpec {
            id,
            name,
            payment_type,
            amount_cents: payment_amount_cents,
            terminal: None,
        }],
        rounding_cents,
    );

    SaleInput {
        common,
        fdm_ref: original_fdm_ref.map(|r| FdmReferenceInput {
            fdm_id: r.fdm_id.clone(),
            fdm_date_time: r.fdm_date_time.clone(),
            event_label: r.event_label,
            event_counter: r.event_counter,
            total_counter: r.total_counter,
        }),
        cost_center,
        transaction,
        financials,
    }
}

/// [`build_sale_input`] for a sale paid in several parts (split
/// payment, meal vouchers): one PAYMENT line per settled part, in the
/// settlement's order (cash last), and the cash rounding on its own
/// ROUNDING line right after the cash payment.
pub fn build_sale_input_split(
    config: &PosConfig,
    identity: &SoftwareIdentity,
    order: &Order,
    lines: &[OrderLine],
    ticket_number: i64,
    booking: &Booking,
    settlement: &Settlement,
) -> SaleInput {
    let mut sale = build_sale_input(
        config,
        identity,
        order,
        lines,
        ticket_number,
        booking,
        PaymentType::Cash,
        0,
        0,
        None,
    );
    let parts: Vec<_> = settlement
        .payments
        .iter()
        .map(|p| {
            // A card the linked terminal took says its own type.
            let payment_type = p.payment_type();
            let (id, name) = payment_line_identity(payment_type);
            PaymentSpec {
                id,
                name,
                payment_type,
                amount_cents: p.amount_cents,
                terminal: p.terminal_card(),
            }
        })
        .collect();
    sale.financials = financial_lines(&parts, settlement.rounding_cents);
    sale
}

/// One payment line to write: its identity and amount, and what the
/// linked terminal returned for it (a card taken on the terminal).
struct PaymentSpec<'a> {
    id: &'a str,
    name: &'a str,
    payment_type: PaymentType,
    amount_cents: i64,
    terminal: Option<&'a TerminalCard>,
}

/// The `financials` of a sale: a PAYMENT line per payment, and
/// `rounding_cents` (if any) on a ROUNDING line of the cash payment,
/// right after it (FAQ Q403). Only cash is rounded.
///
/// A payment typed by the operator is `MANUAL`. A card the linked
/// terminal took is `AUTOMATIC` ("EFT, autres liens"): the brand is the
/// `provider` and the terminal's transaction id the `reference`.
fn financial_lines(payments: &[PaymentSpec<'_>], rounding_cents: i64) -> Vec<PaymentLineInput> {
    let line = |spec: &PaymentSpec<'_>, amount_cents: i64, amount_type| PaymentLineInput {
        id: spec.id.to_string(),
        name: spec.name.to_string(),
        payment_type: spec.payment_type,
        provider: spec.terminal.and_then(|t| t.brand.clone()),
        input_method: if spec.terminal.is_some() {
            InputMethod::Automatic
        } else {
            InputMethod::Manual
        },
        amount: eur(amount_cents),
        amount_type,
        foreign_currency: None,
        reference: spec.terminal.and_then(|t| t.reference.clone()),
        drawer: None,
    };
    // A sale settled at 0,00 EUR (100 % discount, "Offert"): FAQ Q206 b
    // allows an empty `financials` array (or a `PAY 0` cash line). The
    // empty array is sent: no payment row appears in the reports for a
    // payment that moved no money. The N event and its VAT ticket exist
    // all the same (Q206 a, Q209).
    if rounding_cents == 0 && payments.iter().all(|p| p.amount_cents == 0) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for spec in payments {
        out.push(line(spec, spec.amount_cents, PaymentLineType::Payment));
        if rounding_cents != 0 && spec.payment_type == PaymentType::Cash {
            out.push(line(spec, rounding_cents, PaymentLineType::Rounding));
        }
    }
    out
}

// ── Event P - Order (pro forma) ────────────────────────────────

/// Build an `OrderInput` (event P) for an open table / interrupted sale.
/// `lines` are the order's entries not yet transmitted, corrections
/// included. Orders are not printed in v1.0.0 (no kitchen ticket).
pub fn build_order_input(
    config: &PosConfig,
    identity: &SoftwareIdentity,
    order: &Order,
    lines: &[OrderLine],
    ticket_number: i64,
    booking: &Booking,
) -> OrderInput {
    let common = build_common_fields(
        config,
        identity,
        ticket_number,
        &order.user_insz,
        booking,
        TicketMedium::None,
    );
    let transaction = build_transaction(lines, NegQuantityReason::Correction);
    let table = order.table_number.unwrap_or(0);
    let cost_center = build_table_cost_center(table, &order_reference(order));

    OrderInput {
        common,
        cost_center,
        transaction,
    }
}

/// Build a `PreBillInput` (event P) for a provisional bill / account overview.
pub fn build_pre_bill_input(
    config: &PosConfig,
    identity: &SoftwareIdentity,
    order: &Order,
    lines: &[OrderLine],
    ticket_number: i64,
    booking: &Booking,
) -> PreBillInput {
    let common = build_common_fields(
        config,
        identity,
        ticket_number,
        &order.user_insz,
        booking,
        TicketMedium::Paper,
    );
    let transaction = build_transaction(lines, NegQuantityReason::Correction);
    let cost_center = order
        .table_number
        .map(|t| build_table_cost_center(t, &order_reference(order)));

    PreBillInput {
        common,
        cost_center,
        transaction,
    }
}

// ── Event P - Cost center change (table transfer) ─────────────

/// Build a `CostCenterChangeInput` (event P, `signCostCenterChange`,
/// Basic Set M122): the consolidated `lines` of the order leave table
/// `from_table` (quantity -q, `negQuantityReason` `COST_CENTER_CHANGE`)
/// and arrive on `to_table` (quantity +q), one-to-one, under the same
/// `reference` (the order's). Price changes already on a line travel
/// with it: same id, name, scope, type and groupingId on both sides
/// (producers FAQ Q304 d), negated on the from side. Nothing is
/// printed (`ticketMedium` NONE, as the fixture).
#[expect(
    clippy::too_many_arguments,
    reason = "the builder takes the spec's inputs (config, identity, order, lines, booking date, ...) as distinct arguments; a bag struct would only move them"
)]
pub fn build_cost_center_change_input(
    config: &PosConfig,
    identity: &SoftwareIdentity,
    order: &Order,
    lines: &[OrderLine],
    line_changes: &crate::price_change::LineChanges,
    from_table: i32,
    to_table: i32,
    ticket_number: i64,
    booking: &Booking,
) -> CostCenterChangeInput {
    let common = build_common_fields(
        config,
        identity,
        ticket_number,
        &order.user_insz,
        booking,
        TicketMedium::None,
    );
    let reference = order_reference(order);

    let mut to_transaction = build_transaction(lines, NegQuantityReason::CostCenterChange);
    crate::price_change::apply(&mut to_transaction, lines, line_changes);

    let negated_lines: Vec<OrderLine> = lines
        .iter()
        .map(|l| OrderLine {
            // `i32::MIN` has no positive twin; it saturates instead of
            // overflowing (a quantity that large is never real).
            quantity: l.quantity.saturating_neg(),
            ..l.clone()
        })
        .collect();
    let negated_changes: crate::price_change::LineChanges = line_changes
        .iter()
        .map(|(id, changes)| {
            (
                *id,
                changes
                    .iter()
                    .map(super::price_change::LineChange::negated)
                    .collect(),
            )
        })
        .collect();
    let mut from_transaction =
        build_transaction(&negated_lines, NegQuantityReason::CostCenterChange);
    crate::price_change::apply(&mut from_transaction, &negated_lines, &negated_changes);

    CostCenterChangeInput {
        common,
        transfer: TransferInput {
            from: vec![TransferItemInput {
                cost_center: build_table_cost_center(from_table, &reference),
                transaction: from_transaction,
            }],
            to: vec![TransferItemInput {
                cost_center: build_table_cost_center(to_table, &reference),
                transaction: to_transaction,
            }],
        },
    }
}

// ── Event C - Copy ─────────────────────────────────────────────

/// Build a `CopyInput` for reprinting a previous event.
/// `fdm_ref` references the original event (fdmId + eventLabel + counters).
pub fn build_copy_input(
    config: &PosConfig,
    identity: &SoftwareIdentity,
    ticket_number: i64,
    employee_insz: &str,
    booking: &Booking,
    original_ref: &FdmReference,
) -> CopyInput {
    let common = build_common_fields(
        config,
        identity,
        ticket_number,
        employee_insz,
        booking,
        TicketMedium::Paper,
    );

    CopyInput {
        common,
        fdm_ref: FdmReferenceInput {
            fdm_id: original_ref.fdm_id.clone(),
            fdm_date_time: original_ref.fdm_date_time.clone(),
            event_label: original_ref.event_label,
            event_counter: original_ref.event_counter,
            total_counter: original_ref.total_counter,
        },
    }
}

// ── Event F - Payment correction ───────────────────────────────

/// Build a `PaymentCorrectionInput` (event F, `signPaymentCorrection`,
/// Basic Set M132): a sale's payment line of `amount_cents` typed
/// `from` is taken off (negative PAYMENT line) and the same amount is
/// put on `to` (positive PAYMENT line). `original_ref` is the FDM
/// reference of the corrected sale. Both lines are typed by hand
/// (`MANUAL`), the cash drawer is not named (nothing is put in or out of
/// it) and nothing is printed (`ticketMedium: NONE`, as the fixture).
#[expect(
    clippy::too_many_arguments,
    reason = "the builder takes the spec's inputs (config, identity, order, lines, booking date, ...) as distinct arguments; a bag struct would only move them"
)]
pub fn build_payment_correction_input(
    config: &PosConfig,
    identity: &SoftwareIdentity,
    ticket_number: i64,
    employee_insz: &str,
    booking: &Booking,
    original_ref: &FdmReference,
    from: PaymentType,
    to: PaymentType,
    amount_cents: i64,
) -> PaymentCorrectionInput {
    let common = build_common_fields(
        config,
        identity,
        ticket_number,
        employee_insz,
        booking,
        TicketMedium::None,
    );
    let line = |payment_type: PaymentType, cents: i64| {
        let (id, name) = payment_line_identity(payment_type);
        PaymentLineInput {
            id: id.to_string(),
            name: name.to_string(),
            payment_type,
            provider: None,
            input_method: InputMethod::Manual,
            amount: eur(cents),
            amount_type: PaymentLineType::Payment,
            foreign_currency: None,
            reference: None,
            drawer: None,
        }
    };
    PaymentCorrectionInput {
        common,
        financials: vec![line(from, -amount_cents), line(to, amount_cents)],
        fdm_ref: FdmReferenceInput {
            fdm_id: original_ref.fdm_id.clone(),
            fdm_date_time: original_ref.fdm_date_time.clone(),
            event_label: original_ref.event_label,
            event_counter: original_ref.event_counter,
            total_counter: original_ref.total_counter,
        },
    }
}

// ── Event I - Invoice ──────────────────────────────────────────

/// Build an `InvoiceInput` (event I) for a B2B invoice covering one or
/// more prior sales. `fdm_refs` reference the underlying N events
/// (the M150 fixture shows an invoice consolidating two sales).
#[expect(
    clippy::too_many_arguments,
    reason = "the builder takes the spec's inputs (config, identity, order, lines, booking date, ...) as distinct arguments; a bag struct would only move them"
)]
pub fn build_invoice_input(
    config: &PosConfig,
    identity: &SoftwareIdentity,
    ticket_number: i64,
    employee_insz: &str,
    booking: &Booking,
    invoice_no: &str,
    customer_vat_no: &str,
    fdm_refs: &[FdmReference],
) -> InvoiceInput {
    let common = build_common_fields(
        config,
        identity,
        ticket_number,
        employee_insz,
        booking,
        TicketMedium::Paper,
    );

    InvoiceInput {
        common,
        invoice_no: invoice_no.to_string(),
        customer_vat_no: customer_vat_no.to_string(),
        cost_center: None,
        fdm_refs: fdm_refs
            .iter()
            .map(|r| FdmReferenceInput {
                fdm_id: r.fdm_id.clone(),
                fdm_date_time: r.fdm_date_time.clone(),
                event_label: r.event_label,
                event_counter: r.event_counter,
                total_counter: r.total_counter,
            })
            .collect(),
    }
}

// ── Event S - Social (Work In/Out) ─────────────────────────────

/// Build a `WorkInOutInput` for employee clock in/out.
pub fn build_work_in_out(
    config: &PosConfig,
    identity: &SoftwareIdentity,
    ticket_number: i64,
    employee_insz: &str,
    booking: &Booking,
) -> WorkInOutInput {
    WorkInOutInput {
        common: build_common_fields(
            config,
            identity,
            ticket_number,
            employee_insz,
            booking,
            TicketMedium::None,
        ),
    }
}

// ── Event R - Reports ──────────────────────────────────────────

/// Data needed to build turnover report inputs.
#[derive(Debug)]
pub struct TurnoverReportData {
    pub pos_devices: Vec<PosDeviceInput>,
    pub fdm_devices: Vec<FdmDeviceInput>,
    pub turnover: TurnoverInput,
}

/// Build a `ReportTurnoverXInput` (non-resetting mid-day report).
pub fn build_report_turnover_x(
    config: &PosConfig,
    identity: &SoftwareIdentity,
    ticket_number: i64,
    employee_insz: &str,
    booking: &Booking,
    data: TurnoverReportData,
) -> ReportTurnoverXInput {
    let common = build_common_fields(
        config,
        identity,
        ticket_number,
        employee_insz,
        booking,
        TicketMedium::Paper,
    );

    ReportTurnoverXInput {
        common,
        pos_devices: data.pos_devices,
        fdm_devices: data.fdm_devices,
        turnover: data.turnover,
    }
}

/// Build a `ReportTurnoverZInput` (end-of-day report, resets counters).
#[expect(
    clippy::too_many_arguments,
    reason = "the builder takes the spec's inputs (config, identity, order, lines, booking date, ...) as distinct arguments; a bag struct would only move them"
)]
pub fn build_report_turnover_z(
    config: &PosConfig,
    identity: &SoftwareIdentity,
    ticket_number: i64,
    employee_insz: &str,
    booking: &Booking,
    report_no: i64,
    report_booking_date: &str,
    data: TurnoverReportData,
) -> ReportTurnoverZInput {
    let common = build_common_fields(
        config,
        identity,
        ticket_number,
        employee_insz,
        booking,
        TicketMedium::Paper,
    );

    ReportTurnoverZInput {
        common,
        report_no,
        report_booking_date: report_booking_date.to_string(),
        pos_devices: data.pos_devices,
        fdm_devices: data.fdm_devices,
        turnover: data.turnover,
    }
}

/// Data needed to build user report inputs.
#[derive(Debug)]
pub struct UserReportData {
    pub pos_devices: Vec<PosDeviceInput>,
    pub fdm_devices: Vec<FdmDeviceInput>,
    pub users: Vec<UserItemInput>,
}

/// Build a `ReportUserXInput` (non-resetting user report).
pub fn build_report_user_x(
    config: &PosConfig,
    identity: &SoftwareIdentity,
    ticket_number: i64,
    employee_insz: &str,
    booking: &Booking,
    data: UserReportData,
) -> ReportUserXInput {
    let common = build_common_fields(
        config,
        identity,
        ticket_number,
        employee_insz,
        booking,
        TicketMedium::Paper,
    );

    ReportUserXInput {
        common,
        pos_devices: data.pos_devices,
        fdm_devices: data.fdm_devices,
        users: data.users,
    }
}

/// Build a `ReportUserZInput` (end-of-day user report).
#[expect(
    clippy::too_many_arguments,
    reason = "the builder takes the spec's inputs (config, identity, order, lines, booking date, ...) as distinct arguments; a bag struct would only move them"
)]
pub fn build_report_user_z(
    config: &PosConfig,
    identity: &SoftwareIdentity,
    ticket_number: i64,
    employee_insz: &str,
    booking: &Booking,
    report_no: i64,
    report_booking_date: &str,
    data: UserReportData,
) -> ReportUserZInput {
    let common = build_common_fields(
        config,
        identity,
        ticket_number,
        employee_insz,
        booking,
        TicketMedium::Paper,
    );

    ReportUserZInput {
        common,
        report_no,
        report_booking_date: report_booking_date.to_string(),
        pos_devices: data.pos_devices,
        fdm_devices: data.fdm_devices,
        users: data.users,
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_fdm_time_is_printed_in_belgian_time() {
        for (utc, local) in [
            // Winter, summer, and the FDM's own fraction.
            ("2026-12-25T17:27:36Z", "2026-12-25T18:27:36+01:00"),
            ("2026-06-23T09:35:18.472Z", "2026-06-23T11:35:18.472+02:00"),
            // Already local, and a text that is no date-time.
            ("2026-04-12T19:30:01+02:00", "2026-04-12T19:30:01+02:00"),
            ("20260101120000", "20260101120000"),
        ] {
            assert_eq!(super::fdm_time_in_belgium(utc), local);
        }
    }

    /// A booking period for tests.
    fn bk(period_id: &str) -> Booking {
        Booking {
            period_id: period_id.to_string(),
            date: "2026-07-03".to_string(),
        }
    }

    /// The identity of the Linux shell at version 1.0.0.
    fn ident() -> SoftwareIdentity {
        SoftwareIdentity::new("pili-pos/1.0.0").unwrap()
    }

    #[test]
    fn events_carry_the_identity_they_are_built_with() {
        let other = SoftwareIdentity::new("other-pos/9.9.9").unwrap();
        let common = build_common_fields(
            &test_config(),
            &other,
            1,
            "00000000029",
            &bk("bp"),
            TicketMedium::None,
        );
        assert_eq!(common.pos_sw_version, "other-pos/9.9.9");
        let work = build_work_in_out(&test_config(), &other, 1, "00000000029", &bk("bp"));
        assert_eq!(work.common.pos_sw_version, "other-pos/9.9.9");
        let work = build_work_in_out(&test_config(), &ident(), 1, "00000000029", &bk("bp"));
        assert_eq!(work.common.pos_sw_version, "pili-pos/1.0.0");
    }

    #[test]
    fn events_carry_the_booking_date_of_their_period() {
        // A period opened on the 3rd keeps that date after midnight.
        let booking = Booking {
            period_id: "1b4e28ba-2fa1-11d2-883f-0016d3cca427".into(),
            date: "2026-07-03".into(),
        };
        let common = build_common_fields(
            &test_config(),
            &ident(),
            1,
            "00000000029",
            &booking,
            TicketMedium::None,
        );
        assert_eq!(common.booking_date, "2026-07-03");
        assert_eq!(common.booking_period_id, booking.period_id);
    }

    #[test]
    fn pos_date_time_is_belgian_time_whatever_the_system_zone() {
        let common = build_common_fields(
            &test_config(),
            &ident(),
            1,
            "00000000029",
            &bk("bp"),
            TicketMedium::None,
        );
        let at = chrono::DateTime::parse_from_rfc3339(&common.pos_date_time).unwrap();
        let offset = at.offset().local_minus_utc();
        assert!(
            offset == 3600 || offset == 7200,
            "Europe/Brussels is UTC+1 or UTC+2, got {}",
            common.pos_date_time
        );
        // Same instant and same offset as Brussels at that instant.
        let belgian = at.with_timezone(&chrono_tz::Europe::Brussels);
        assert_eq!(
            belgian.to_rfc3339_opts(chrono::SecondsFormat::Millis, false),
            common.pos_date_time
        );
    }

    #[test]
    fn belgian_timestamps_carry_milliseconds_and_the_offset_of_the_season() {
        use chrono::TimeZone;
        let at = |y, m, d, h, min, s, nanos| {
            Utc.with_ymd_and_hms(y, m, d, h, min, s).unwrap() + chrono::Duration::nanoseconds(nanos)
        };
        // Summer (CEST, +02:00), with a nanosecond clock.
        assert_eq!(
            belgian_timestamp(at(2026, 9, 27, 16, 31, 5, 123_456_789)),
            "2026-09-27T18:31:05.123+02:00"
        );
        // Winter (CET, +01:00), a whole second still shows .000.
        assert_eq!(
            belgian_timestamp(at(2026, 11, 3, 14, 1, 25, 0)),
            "2026-11-03T15:01:25.000+01:00"
        );
        // Both sides of the switch to winter time (2026-10-25 01:00 UTC).
        assert_eq!(
            belgian_timestamp(at(2026, 10, 25, 0, 59, 59, 0)),
            "2026-10-25T02:59:59.000+02:00"
        );
        assert_eq!(
            belgian_timestamp(at(2026, 10, 25, 1, 0, 0, 0)),
            "2026-10-25T02:00:00.000+01:00"
        );
    }
    use super::*;
    use crate::inputs::{DepartmentTotalInput, VatTotalInput};
    use crate::types::{EventLabel, PriceChangeScope, PriceChangeType};
    use pos_core::order::{OrderStatus, OrderType};
    use uuid::Uuid;

    fn test_config() -> PosConfig {
        PosConfig {
            pos_id: "CFOD0061234567".to_string(),
            terminal_id: "POS1".to_string(),
            device_id: "DEV001".to_string(),
            restaurant_name: "Restaurant Exemple".to_string(),
            restaurant_address: "Rue Test 1, 1000 Bruxelles".to_string(),
            restaurant_vat: "BE0499999960".to_string(),
            restaurant_est_no: "2123456791".to_string(),
            ..Default::default()
        }
    }

    fn test_order() -> Order {
        Order {
            id: 1,
            table_number: Some(5),
            order_type: OrderType::DineIn,
            status: OrderStatus::Open,
            user_insz: "00000000029".to_string(),
            created_at: chrono::Utc::now(),
            closed_at: None,
            subtotal_cents: 2500,
            total_cents: 2500,
        }
    }

    fn test_lines() -> Vec<OrderLine> {
        vec![OrderLine {
            id: 1,
            order_id: 1,
            menu_item_id: 42,
            quantity: 2,
            unit_price_cents: 1250,
            vat_code: VatCode::B,
            name: "Saumon roll x8".to_string(),
            modifiers_json: None,
            created_at: chrono::Utc::now(),
            department_id: "1".to_string(),
            department_name: "Test".to_string(),
            weight_grams: None,
            weighed_amount_cents: None,
        }]
    }

    #[test]
    fn build_sale_input_structure() {
        let config = test_config();
        let order = test_order();
        let lines = test_lines();
        let bp_id = Uuid::new_v4().to_string();

        let sale = build_sale_input(
            &config,
            &ident(),
            &order,
            &lines,
            1,
            &bk(&bp_id),
            PaymentType::Cash,
            2500,
            0,
            None,
        );

        assert_eq!(sale.common.pos_id, "CFOD0061234567");
        assert_eq!(sale.common.employee_id, "00000000029");
        assert_eq!(sale.common.est_no, "2123456791");
        assert_eq!(sale.transaction.transaction_lines.len(), 1);

        let line = &sale.transaction.transaction_lines[0];
        assert_eq!(line.main_product.product_name, "Saumon roll x8");
        assert!((line.line_total - 25.0).abs() < 0.01);
        assert!((sale.transaction.transaction_total - 25.0).abs() < 0.01);
    }

    #[test]
    fn texts_go_trimmed_and_a_blank_one_is_left_out_or_replaced() {
        use crate::payment::{PaymentPart, settle};
        let (config, order) = (test_config(), test_order());
        let mut lines = test_lines();
        lines[0].name = "  Coca \t".into();
        lines[0].department_name = " Boissons ".into();
        let mut blank = lines[0].clone();
        blank.id = 2;
        blank.menu_item_id = 77;
        blank.name = "\u{200B} \t".into();
        blank.department_name = "  ".into();
        lines.push(blank);
        let mut settlement = settle(5000, &[PaymentPart::terminal(5000, 5)]).unwrap();
        settlement.payments[0].terminal = Some(TerminalCard {
            card_type: PaymentType::CardDebit,
            brand: Some("  ".into()),
            reference: Some(String::new()),
        });
        let sale = build_sale_input_split(
            &config,
            &ident(),
            &order,
            &lines,
            1,
            &bk(&Uuid::new_v4().to_string()),
            &settlement,
        );
        let wire = serde_json::to_value(&sale).unwrap();
        let products: Vec<(&str, &str)> = wire["transaction"]["transactionLines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| {
                (
                    l["mainProduct"]["productName"].as_str().unwrap(),
                    l["mainProduct"]["departmentName"].as_str().unwrap(),
                )
            })
            .collect();
        // A name with nothing left goes as its product id, a department
        // name as its department id.
        assert_eq!(products, [("Coca", "Boissons"), ("77", "1")]);
        // A blank brand or terminal reference is left out, not sent empty.
        let card = &wire["financials"][0];
        assert!(card.get("provider").is_none(), "{card}");
        assert!(card.get("reference").is_none(), "{card}");
        // The ticket rows print the names as signed.
        let rows =
            crate::price_change::ticket_lines(&lines, &crate::price_change::LineChanges::new());
        let printed: Vec<String> = rows
            .iter()
            .map(|r| crate::text::fdm_text(&r.description))
            .collect();
        assert_eq!(printed, ["Coca", "77"]);
    }

    #[test]
    fn a_mandatory_text_with_nothing_left_is_refused_before_sending() {
        let mut config = test_config();
        config.device_id = " \u{200B} ".into();
        let request = crate::fdm_client::SignRequest::new(
            crate::fdm_client::SignMutation::WorkIn,
            &build_work_in_out(&config, &ident(), 1, "00000000029", &bk("x")),
            crate::types::Mode::Normal,
        );
        let err = request.unwrap_err();
        assert!(
            matches!(err, crate::fdm_client::FdmError::Serialization(_)),
            "{err:?}"
        );
        assert_eq!(
            err.outcome(),
            crate::fdm_client::SignOutcome::NotSent,
            "nothing went out"
        );
    }

    #[test]
    fn a_split_sale_has_a_payment_line_per_part_and_the_rounding_after_cash() {
        use crate::payment::{PaymentMethod, PaymentPart, settle};
        let (config, order, lines) = (test_config(), test_order(), test_lines());
        let bp_id = Uuid::new_v4().to_string();
        // 25,00: 3,13 in meal vouchers, 3,97 by card, the rest (17,90)
        // cash. The sale total here is the settlement's, 25,02, so the
        // cash rest 17,92 is rounded down by 0,02.
        let settlement = settle(
            2502,
            &[
                PaymentPart::of(PaymentMethod::MealVoucher, 313),
                PaymentPart::of(PaymentMethod::Card, 397),
                PaymentPart::cash(),
            ],
        )
        .unwrap();
        let sale = build_sale_input_split(
            &config,
            &ident(),
            &order,
            &lines,
            1,
            &bk(&bp_id),
            &settlement,
        );
        let financials = serde_json::to_value(&sale.financials).unwrap();
        let summary: Vec<(String, String, String, f64)> = financials
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f["id"].as_str().unwrap().to_string(),
                    f["type"].as_str().unwrap().to_string(),
                    f["amountType"].as_str().unwrap().to_string(),
                    f["amount"].as_f64().unwrap(),
                )
            })
            .collect();
        let row =
            |id: &str, t: &str, a: &str, x: f64| (id.to_string(), t.to_string(), a.to_string(), x);
        assert_eq!(
            summary,
            [
                row("3", "CHEQUE_MEAL", "PAYMENT", 3.13),
                row("2", "CARD_DEBIT", "PAYMENT", 3.97),
                row("1", "CASH", "PAYMENT", 17.92),
                row("1", "CASH", "ROUNDING", -0.02),
            ]
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one linear scenario: build the sale, check every payment line"
    )]
    fn a_terminal_card_is_an_automatic_line_with_its_brand_and_reference() {
        use crate::payment::{PaymentMethod, PaymentPart, settle};
        let (config, order, lines) = (test_config(), test_order(), test_lines());
        let bp_id = Uuid::new_v4().to_string();
        let mut settlement =
            settle(2502, &[PaymentPart::terminal(1000, 5), PaymentPart::cash()]).unwrap();
        settlement.payments[0].terminal = Some(TerminalCard {
            card_type: PaymentType::CardDebit,
            brand: Some("Bancontact".into()),
            reference: Some("TXN-42".into()),
        });
        let sale = build_sale_input_split(
            &config,
            &ident(),
            &order,
            &lines,
            1,
            &bk(&bp_id),
            &settlement,
        );
        let f = serde_json::to_value(&sale.financials).unwrap();
        assert_eq!(f[0]["id"], "2");
        assert_eq!(f[0]["name"], "Card");
        assert_eq!(f[0]["type"], "CARD_DEBIT");
        assert_eq!(f[0]["inputMethod"], "AUTOMATIC");
        assert_eq!(f[0]["provider"], "Bancontact");
        assert_eq!(f[0]["reference"], "TXN-42");
        // The cash rest stays a manual line, rounded alone.
        assert_eq!(f[1]["type"], "CASH");
        assert_eq!(f[1]["inputMethod"], "MANUAL");
        assert!(f[1].get("provider").is_none());
        assert_eq!(f[2]["amountType"], "ROUNDING");

        // Credit and unspecified cards have a line identity of their own.
        for (card_type, id, name, wire) in [
            (PaymentType::CardCredit, "6", "Credit card", "CARD_CREDIT"),
            (
                PaymentType::CardUnknown,
                "7",
                "Card (type unknown)",
                "CARD_UNKNOWN",
            ),
        ] {
            let mut s = settle(1000, &[PaymentPart::terminal(1000, 5)]).unwrap();
            s.payments[0].terminal = Some(TerminalCard {
                card_type,
                brand: None,
                reference: None,
            });
            let sale =
                build_sale_input_split(&config, &ident(), &order, &lines, 1, &bk(&bp_id), &s);
            let f = serde_json::to_value(&sale.financials).unwrap();
            assert_eq!(
                (f[0]["id"].as_str(), f[0]["name"].as_str()),
                (Some(id), Some(name))
            );
            assert_eq!(f[0]["type"], wire);
            assert_eq!(f[0]["inputMethod"], "AUTOMATIC");
            assert!(f[0].get("provider").is_none() && f[0].get("reference").is_none());
        }
        // A meal-voucher card is the meal voucher line, taken by the terminal.
        let mut s = settle(
            1000,
            &[
                PaymentPart::terminal(400, 5),
                PaymentPart::of(PaymentMethod::MealVoucher, 600),
            ],
        )
        .unwrap();
        let terminal_index = s
            .payments
            .iter()
            .position(|p| p.eft_payment_id.is_some())
            .unwrap();
        s.payments[terminal_index].terminal = Some(TerminalCard {
            card_type: PaymentType::ChequeMeal,
            brand: Some("Edenred".into()),
            reference: Some("TXN-7".into()),
        });
        let sale = build_sale_input_split(&config, &ident(), &order, &lines, 1, &bk(&bp_id), &s);
        let f = serde_json::to_value(&sale.financials).unwrap();
        let auto = f
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["inputMethod"] == "AUTOMATIC")
            .unwrap();
        assert_eq!(auto["id"], "3");
        assert_eq!(auto["name"], "Meal voucher");
        assert_eq!(auto["type"], "CHEQUE_MEAL");
        assert_eq!(auto["provider"], "Edenred");
        assert_eq!(auto["reference"], "TXN-7");
        assert_eq!(auto["amountType"], "PAYMENT");
        let manual = f
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["type"] == "CHEQUE_MEAL" && l["inputMethod"] == "MANUAL")
            .unwrap();
        assert_eq!(manual["id"], "3");
        assert!(manual.get("provider").is_none());
        // A part without terminal data is the manual card, unchanged.
        let manual = settle(1000, &[PaymentPart::of(PaymentMethod::Card, 1000)]).unwrap();
        let sale =
            build_sale_input_split(&config, &ident(), &order, &lines, 1, &bk(&bp_id), &manual);
        let f = serde_json::to_value(&sale.financials).unwrap();
        assert_eq!(f[0]["id"], "2");
        assert_eq!(f[0]["inputMethod"], "MANUAL");
        assert_eq!(f[0]["type"], "CARD_DEBIT");
    }

    #[test]
    fn a_sale_settled_at_zero_sends_empty_financials_faq_q206() {
        use crate::payment::{PaymentPart, settle};
        let (config, order, lines) = (test_config(), test_order(), test_lines());
        let bp_id = Uuid::new_v4().to_string();
        let zero = settle(0, &[PaymentPart::cash()]).unwrap();
        let sale = build_sale_input_split(&config, &ident(), &order, &lines, 1, &bk(&bp_id), &zero);
        let json = serde_json::to_value(&sale).unwrap();
        assert_eq!(json["financials"], serde_json::json!([]));
        // The refund builder follows the same rule.
        let refund = build_sale_input(
            &config,
            &ident(),
            &order,
            &lines,
            1,
            &bk(&bp_id),
            PaymentType::Cash,
            0,
            0,
            None,
        );
        assert!(refund.financials.is_empty());
        // Any money moved keeps its lines.
        let paid = settle(1000, &[PaymentPart::cash()]).unwrap();
        let sale = build_sale_input_split(&config, &ident(), &order, &lines, 1, &bk(&bp_id), &paid);
        assert_eq!(sale.financials.len(), 1);
    }

    #[test]
    fn an_unpaid_settlement_sends_empty_financials() {
        let (config, order, lines) = (test_config(), test_order(), test_lines());
        let bp_id = Uuid::new_v4().to_string();
        let unpaid = crate::payment::Settlement {
            payments: vec![],
            rounding_cents: 0,
        };
        let sale =
            build_sale_input_split(&config, &ident(), &order, &lines, 1, &bk(&bp_id), &unpaid);
        let json = serde_json::to_value(&sale).unwrap();
        assert_eq!(json["financials"], serde_json::json!([]));
    }

    #[test]
    fn sale_input_serializes_to_json() {
        let config = test_config();
        let order = test_order();
        let lines = test_lines();
        let bp_id = Uuid::new_v4().to_string();

        let sale = build_sale_input(
            &config,
            &ident(),
            &order,
            &lines,
            1,
            &bk(&bp_id),
            PaymentType::Cash,
            2500,
            0,
            None,
        );
        let json = serde_json::to_string(&sale).unwrap();

        assert!(json.contains("posId"));
        assert!(json.contains("posFiscalTicketNo"));
        assert!(json.contains("transactionLines"));
        assert!(json.contains("productName"));
        assert!(json.contains("estNo"));
    }

    #[test]
    fn build_order_input_has_cost_center() {
        let config = test_config();
        let order = test_order();
        let lines = test_lines();
        let bp_id = Uuid::new_v4().to_string();

        let order_input = build_order_input(&config, &ident(), &order, &lines, 1, &bk(&bp_id));

        assert_eq!(order_input.cost_center.id, "T05");
        assert_eq!(
            order_input.cost_center.cost_center_type,
            CostCenterType::Table
        );
        assert_eq!(order_input.cost_center.reference, order_reference(&order));
        assert_eq!(order_input.transaction.transaction_lines.len(), 1);
    }

    #[test]
    fn build_copy_input_references_original() {
        let config = test_config();
        let bp_id = Uuid::new_v4().to_string();
        let original = FdmReference {
            fdm_id: "FDM001".to_string(),
            fdm_date_time: "2026-04-09T19:00:00+02:00".to_string(),
            event_label: EventLabel::N,
            event_counter: 42,
            total_counter: 100,
        };

        let copy = build_copy_input(&config, &ident(), 2, "00000000029", &bk(&bp_id), &original);

        assert_eq!(copy.fdm_ref.fdm_id, "FDM001");
        assert_eq!(copy.fdm_ref.event_counter, 42);
        assert_eq!(copy.fdm_ref.total_counter, 100);
    }

    #[test]
    fn a_payment_correction_takes_the_amount_off_one_method_and_puts_it_on_another() {
        let config = test_config();
        let bp_id = Uuid::new_v4().to_string();
        let original = FdmReference {
            fdm_id: "FDM001".to_string(),
            fdm_date_time: "2026-04-09T19:00:00+02:00".to_string(),
            event_label: EventLabel::N,
            event_counter: 14,
            total_counter: 50,
        };
        let input = build_payment_correction_input(
            &config,
            &ident(),
            3,
            "00000000029",
            &bk(&bp_id),
            &original,
            PaymentType::Cash,
            PaymentType::CardDebit,
            5200,
        );
        let json = serde_json::to_value(&input).unwrap();
        assert_eq!(json["ticketMedium"], "NONE");
        assert!(json.get("drawer").is_none());
        assert!(json.get("transaction").is_none());
        assert_eq!(json["fdmRef"]["eventCounter"], 14);
        assert_eq!(json["fdmRef"]["eventLabel"], "N");
        let f = json["financials"].as_array().unwrap();
        assert_eq!(f.len(), 2);
        assert_eq!(
            (
                f[0]["type"].as_str(),
                f[0]["amount"].as_f64(),
                f[0]["id"].as_str()
            ),
            (Some("CASH"), Some(-52.0), Some("1"))
        );
        assert_eq!(
            (
                f[1]["type"].as_str(),
                f[1]["amount"].as_f64(),
                f[1]["id"].as_str()
            ),
            (Some("CARD_DEBIT"), Some(52.0), Some("2"))
        );
        assert!(f.iter().all(|l| l["inputMethod"] == "MANUAL"
            && l["amountType"] == "PAYMENT"
            && l.get("drawer").is_none()));
    }

    #[test]
    // covers: FAQ_Q301
    fn negative_quantity_reason_depends_on_the_sale() {
        let config = test_config();
        let order = test_order();
        let lines = vec![OrderLine {
            id: 1,
            order_id: 1,
            menu_item_id: 42,
            quantity: -2,
            unit_price_cents: 1250,
            vat_code: VatCode::B,
            name: "Saumon roll x8".to_string(),
            modifiers_json: None,
            created_at: chrono::Utc::now(),
            department_id: "1".to_string(),
            department_name: "Test".to_string(),
            weight_grams: None,
            weighed_amount_cents: None,
        }];
        let bp_id = Uuid::new_v4().to_string();
        let original = FdmReference {
            fdm_id: "CBX01000042".into(),
            fdm_date_time: "2026-07-03T12:34:57+02:00".into(),
            event_label: EventLabel::N,
            event_counter: 15,
            total_counter: 59,
        };
        let reason = |fdm_ref: Option<&FdmReference>| {
            build_sale_input(
                &config,
                &ident(),
                &order,
                &lines,
                1,
                &bk(&bp_id),
                PaymentType::Cash,
                -2500,
                0,
                fdm_ref,
            )
            .transaction
            .transaction_lines[0]
                .main_product
                .neg_quantity_reason
        };

        // Refund of a signed ticket vs correction before the sale closes.
        assert_eq!(reason(Some(&original)), Some(NegQuantityReason::Refund));
        assert_eq!(reason(None), Some(NegQuantityReason::Correction));
    }

    #[test]
    fn positive_quantity_has_no_reason() {
        let config = test_config();
        let order = test_order();
        let lines = test_lines();
        let bp_id = Uuid::new_v4().to_string();

        let sale = build_sale_input(
            &config,
            &ident(),
            &order,
            &lines,
            1,
            &bk(&bp_id),
            PaymentType::Cash,
            2500,
            0,
            None,
        );

        let product = &sale.transaction.transaction_lines[0].main_product;
        assert_eq!(product.neg_quantity_reason, None);
    }

    #[test]
    fn refund_sale_includes_fdm_ref() {
        let config = test_config();
        let order = test_order();
        let lines = vec![OrderLine {
            id: 1,
            order_id: 1,
            menu_item_id: 42,
            quantity: -1,
            unit_price_cents: 1250,
            vat_code: VatCode::B,
            name: "Saumon roll x8".to_string(),
            modifiers_json: None,
            created_at: chrono::Utc::now(),
            department_id: "1".to_string(),
            department_name: "Test".to_string(),
            weight_grams: None,
            weighed_amount_cents: None,
        }];
        let bp_id = Uuid::new_v4().to_string();
        let original_ref = FdmReference {
            fdm_id: "FDM001".to_string(),
            fdm_date_time: "2026-04-12T19:00:00+02:00".to_string(),
            event_label: EventLabel::N,
            event_counter: 42,
            total_counter: 100,
        };

        let sale = build_sale_input(
            &config,
            &ident(),
            &order,
            &lines,
            2,
            &bk(&bp_id),
            PaymentType::Cash,
            -1250,
            0,
            Some(&original_ref),
        );

        let fdm_ref = sale.fdm_ref.clone().expect("refund should have fdm_ref");
        assert_eq!(fdm_ref.fdm_id, "FDM001");
        assert_eq!(fdm_ref.event_label, EventLabel::N);
        assert_eq!(fdm_ref.event_counter, 42);
        assert_eq!(fdm_ref.total_counter, 100);

        // Verify JSON serialization includes fdmRef
        let json = serde_json::to_string(&sale).unwrap();
        assert!(json.contains("fdmRef"));
        assert!(json.contains("FDM001"));
    }

    #[test]
    fn normal_sale_has_no_fdm_ref() {
        let config = test_config();
        let order = test_order();
        let lines = test_lines();
        let bp_id = Uuid::new_v4().to_string();

        let sale = build_sale_input(
            &config,
            &ident(),
            &order,
            &lines,
            1,
            &bk(&bp_id),
            PaymentType::Cash,
            2500,
            0,
            None,
        );
        assert!(sale.fdm_ref.is_none());

        // Verify JSON serialization does NOT include fdmRef
        let json = serde_json::to_string(&sale).unwrap();
        assert!(!json.contains("fdmRef"));
    }

    #[test]
    fn build_pre_bill_has_transaction() {
        let config = test_config();
        let order = test_order();
        let lines = test_lines();
        let bp_id = Uuid::new_v4().to_string();

        let pre_bill = build_pre_bill_input(&config, &ident(), &order, &lines, 1, &bk(&bp_id));
        assert!((pre_bill.transaction.transaction_total - 25.0).abs() < 0.01);
        assert!(pre_bill.cost_center.is_some());
    }

    // ── ticketMedium per event type (POS description v2.2 §1) ──────
    //
    // Sale/pre-bill are printed (Paper); Order and Work In/Out are
    // never printed on their own (None).

    #[test]
    fn sale_has_paper_ticket_medium() {
        let config = test_config();
        let order = test_order();
        let lines = test_lines();
        let sale = build_sale_input(
            &config,
            &ident(),
            &order,
            &lines,
            1,
            &bk("bp"),
            PaymentType::Cash,
            2500,
            0,
            None,
        );
        assert_eq!(sale.common.ticket_medium, TicketMedium::Paper);
    }

    #[test]
    fn order_has_no_ticket_medium() {
        let config = test_config();
        let order = test_order();
        let lines = test_lines();
        let order_input = build_order_input(&config, &ident(), &order, &lines, 1, &bk("bp"));
        assert_eq!(order_input.common.ticket_medium, TicketMedium::None);
    }

    #[test]
    fn pre_bill_has_paper_ticket_medium() {
        let config = test_config();
        let order = test_order();
        let lines = test_lines();
        let pre_bill = build_pre_bill_input(&config, &ident(), &order, &lines, 1, &bk("bp"));
        assert_eq!(pre_bill.common.ticket_medium, TicketMedium::Paper);
    }

    #[test]
    fn work_in_out_has_no_ticket_medium() {
        let config = test_config();
        let w = build_work_in_out(&config, &ident(), 1, "00000000029", &bk("bp"));
        assert_eq!(w.common.ticket_medium, TicketMedium::None);
        assert_eq!(w.common.employee_id, "00000000029");
    }

    // ── build_work_in_out (S event) ─────────────────────────────

    #[test]
    fn work_in_out_carries_identity_and_serializes() {
        let config = test_config();
        let bp_id = Uuid::new_v4().to_string();
        let w = build_work_in_out(&config, &ident(), 7, "94060242576", &bk(&bp_id));
        assert_eq!(w.common.pos_id, "CFOD0061234567");
        assert_eq!(w.common.pos_fiscal_ticket_no, 7);
        assert_eq!(w.common.employee_id, "94060242576");
        assert_eq!(w.common.booking_period_id, bp_id);

        let json = serde_json::to_string(&w).unwrap();
        assert!(json.contains("\"posFiscalTicketNo\":7"));
        assert!(json.contains("\"employeeId\":\"94060242576\""));
        // WorkInOutInput has no fields beyond CommonFields.
        assert!(!json.contains("transaction"));
    }

    // ── build_invoice_input (I event) ───────────────────────────

    #[test]
    fn invoice_input_field_by_field() {
        let config = test_config();
        let bp_id = Uuid::new_v4().to_string();
        let refs = vec![
            FdmReference {
                fdm_id: "CBX01000042".to_string(),
                fdm_date_time: "2026-04-12T19:00:00+02:00".to_string(),
                event_label: EventLabel::N,
                event_counter: 1,
                total_counter: 10,
            },
            FdmReference {
                fdm_id: "CBX01000042".to_string(),
                fdm_date_time: "2026-04-12T19:05:00+02:00".to_string(),
                event_label: EventLabel::N,
                event_counter: 2,
                total_counter: 11,
            },
        ];

        let invoice = build_invoice_input(
            &config,
            &ident(),
            3,
            "00000000029",
            &bk(&bp_id),
            "INV-2026-001",
            "BE0123456789",
            &refs,
        );

        assert_eq!(invoice.invoice_no, "INV-2026-001");
        assert_eq!(invoice.customer_vat_no, "BE0123456789");
        assert!(invoice.cost_center.is_none());
        assert_eq!(invoice.fdm_refs.len(), 2);
        assert_eq!(invoice.fdm_refs[0].event_counter, 1);
        assert_eq!(invoice.fdm_refs[1].event_counter, 2);
        assert_eq!(invoice.common.ticket_medium, TicketMedium::Paper);

        let json = serde_json::to_string(&invoice).unwrap();
        assert!(json.contains("\"invoiceNo\":\"INV-2026-001\""));
        assert!(json.contains("\"customerVatNo\":\"BE0123456789\""));
        assert!(json.contains("\"fdmRefs\""));
    }

    #[test]
    fn invoice_input_with_no_underlying_sales_has_empty_refs() {
        let config = test_config();
        let invoice = build_invoice_input(
            &config,
            &ident(),
            1,
            "00000000029",
            &bk("bp"),
            "INV-1",
            "BE1",
            &[],
        );
        assert!(invoice.fdm_refs.is_empty());
    }

    // ── Report builders (R event: X/Z turnover + user) ──────────

    fn empty_turnover_data() -> TurnoverReportData {
        TurnoverReportData {
            pos_devices: vec![],
            fdm_devices: vec![],
            turnover: TurnoverInput {
                transactions: vec![],
                departments: vec![],
                vats: vec![],
                payments: vec![],
                drawers_open_count: 0,
                neg_quantities: vec![],
                price_changes: vec![],
                invoices: None,
            },
        }
    }

    #[test]
    fn report_turnover_x_is_not_resetting_and_has_no_report_no() {
        let config = test_config();
        let x = build_report_turnover_x(
            &config,
            &ident(),
            100,
            "00000000029",
            &bk("bp"),
            empty_turnover_data(),
        );
        assert_eq!(x.common.pos_fiscal_ticket_no, 100);
        assert_eq!(x.common.ticket_medium, TicketMedium::Paper);
        // ReportTurnoverXInput has no report_no field at all - X never
        // resets counters (unlike Z).
        let json = serde_json::to_string(&x).unwrap();
        assert!(!json.contains("reportNo"));
    }

    #[test]
    fn report_turnover_z_carries_report_no_and_booking_date() {
        let config = test_config();
        let z = build_report_turnover_z(
            &config,
            &ident(),
            101,
            "00000000029",
            &bk("bp"),
            42,
            "2026-04-12",
            empty_turnover_data(),
        );
        assert_eq!(z.report_no, 42);
        assert_eq!(z.report_booking_date, "2026-04-12");
        let json = serde_json::to_string(&z).unwrap();
        assert!(json.contains("\"reportNo\":42"));
        assert!(json.contains("\"reportBookingDate\":\"2026-04-12\""));
    }

    fn empty_user_data() -> UserReportData {
        UserReportData {
            pos_devices: vec![],
            fdm_devices: vec![],
            users: vec![],
        }
    }

    #[test]
    fn report_user_x_has_no_report_no() {
        let config = test_config();
        let x = build_report_user_x(
            &config,
            &ident(),
            102,
            "00000000029",
            &bk("bp"),
            empty_user_data(),
        );
        let json = serde_json::to_string(&x).unwrap();
        assert!(!json.contains("reportNo"));
        assert_eq!(x.common.ticket_medium, TicketMedium::Paper);
    }

    #[test]
    fn report_user_z_carries_report_no() {
        let config = test_config();
        let z = build_report_user_z(
            &config,
            &ident(),
            103,
            "00000000029",
            &bk("bp"),
            42,
            "2026-04-12",
            empty_user_data(),
        );
        assert_eq!(z.report_no, 42);
        assert_eq!(z.report_booking_date, "2026-04-12");
    }

    #[test]
    fn turnover_report_carries_department_and_vat_totals_through() {
        let config = test_config();
        let mut data = empty_turnover_data();
        data.turnover.departments.push(DepartmentTotalInput {
            department_id: "12".to_string(),
            department_name: "Sushi".to_string(),
            amount: 125.50,
        });
        data.turnover.vats.push(VatTotalInput {
            label: VatLabel::B,
            rate: 12.0,
            taxable_amount: 112.05,
            vat_amount: 13.45,
            total_amount: 125.50,
        });
        data.turnover.drawers_open_count = 3;

        let x = build_report_turnover_x(&config, &ident(), 1, "00000000029", &bk("bp"), data);
        assert_eq!(x.turnover.departments.len(), 1);
        assert_eq!(x.turnover.departments[0].department_id, "12");
        assert_eq!(x.turnover.vats[0].label, VatLabel::B);
        assert_eq!(x.turnover.drawers_open_count, 3);
    }

    // ── build_transaction edge cases ────────────────────────────

    #[test]
    fn empty_order_has_zero_total_and_no_lines() {
        let config = test_config();
        let order = test_order();
        let bp_id = Uuid::new_v4().to_string();

        let sale = build_sale_input(
            &config,
            &ident(),
            &order,
            &[], // no lines at all
            1,
            &bk(&bp_id),
            PaymentType::Cash,
            0,
            0,
            None,
        );
        assert!(sale.transaction.transaction_lines.is_empty());
        assert_eq!(sale.transaction.transaction_total, 0.0);
    }

    #[test]
    fn department_id_and_name_are_carried_through_to_the_product() {
        let config = test_config();
        let order = test_order();
        let lines = vec![OrderLine {
            id: 1,
            order_id: 1,
            menu_item_id: 42,
            quantity: 1,
            unit_price_cents: 1000,
            vat_code: VatCode::C,
            name: "Takeaway roll".to_string(),
            modifiers_json: None,
            created_at: chrono::Utc::now(),
            department_id: "12".to_string(),
            department_name: "Sushi".to_string(),
            weight_grams: None,
            weighed_amount_cents: None,
        }];
        let sale = build_sale_input(
            &config,
            &ident(),
            &order,
            &lines,
            1,
            &bk("bp"),
            PaymentType::Cash,
            1000,
            0,
            None,
        );
        let product = &sale.transaction.transaction_lines[0].main_product;
        assert_eq!(product.department_id, "12");
        assert_eq!(product.department_name, "Sushi");
        assert_eq!(product.vats[0].label, VatLabel::C);
    }

    #[test]
    fn gtin_is_absent_from_serialized_product() {
        // GTIN is Option<String> and never populated by build_transaction
        // (no barcode scanning in the MVP) - the JSON key must be
        // entirely absent, not `null`, per skip_serializing_if.
        let config = test_config();
        let order = test_order();
        let lines = test_lines();
        let sale = build_sale_input(
            &config,
            &ident(),
            &order,
            &lines,
            1,
            &bk("bp"),
            PaymentType::Cash,
            2500,
            0,
            None,
        );
        let json = serde_json::to_string(&sale).unwrap();
        assert!(!json.contains("gtin"));
    }

    #[test]
    fn many_lines_transaction_total_sums_exactly() {
        let config = test_config();
        let order = test_order();
        let lines: Vec<OrderLine> = (0..12)
            .map(|i| OrderLine {
                id: i,
                order_id: 1,
                menu_item_id: i,
                quantity: i32::try_from(i % 3).unwrap() + 1,
                unit_price_cents: 100 * (i + 1),
                vat_code: VatCode::B,
                name: format!("Item {i}"),
                modifiers_json: None,
                created_at: chrono::Utc::now(),
                department_id: "1".to_string(),
                department_name: "Food".to_string(),
                weight_grams: None,
                weighed_amount_cents: None,
            })
            .collect();
        let expected_cents: i64 = lines
            .iter()
            .map(|l| l.unit_price_cents * i64::from(l.quantity))
            .sum();

        let sale = build_sale_input(
            &config,
            &ident(),
            &order,
            &lines,
            1,
            &bk("bp"),
            PaymentType::Cash,
            expected_cents,
            0,
            None,
        );
        assert_eq!(sale.transaction.transaction_total, eur(expected_cents));
        assert_eq!(sale.transaction.transaction_lines.len(), 12);
    }

    /// Every amount a message carries, as serialised: never more than
    /// two decimals (POS spec v2.2: a multiple of 0.01), whatever the
    /// prices and quantities.
    #[test]
    fn amounts_are_serialised_as_exact_cents() {
        fn check(v: &serde_json::Value, path: &str, bad: &mut Vec<String>) {
            match v {
                serde_json::Value::Object(m) => {
                    for (k, v) in m {
                        check(v, &format!("{path}.{k}"), bad);
                    }
                }
                serde_json::Value::Array(a) => {
                    for (i, v) in a.iter().enumerate() {
                        check(v, &format!("{path}[{i}]"), bad);
                    }
                }
                serde_json::Value::Number(n) => {
                    let s = n.to_string();
                    if s.split_once('.').is_some_and(|(_, d)| d.len() > 2) || s.contains('e') {
                        bad.push(format!("{path} = {s}"));
                    }
                }
                _ => {}
            }
        }
        let config = test_config();
        let order = test_order();
        let mut bad = Vec::new();
        // Prices with every cent ending, quantities up to 25, refunds.
        for price in (1..=2_000)
            .step_by(7)
            .chain([110, 115, 330, 995, 1_999, 123_456])
        {
            let lines: Vec<OrderLine> = (1..=25)
                .step_by(4)
                .flat_map(|q| [q, -q])
                .enumerate()
                .map(|(i, quantity)| OrderLine {
                    id: i64::try_from(i).unwrap(),
                    order_id: 1,
                    menu_item_id: i64::try_from(i).unwrap(),
                    quantity,
                    unit_price_cents: price + i64::try_from(i).unwrap(),
                    vat_code: VatCode::B,
                    name: "Item".to_string(),
                    modifiers_json: None,
                    created_at: chrono::Utc::now(),
                    department_id: "1".to_string(),
                    department_name: "Food".to_string(),
                    weight_grams: None,
                    weighed_amount_cents: None,
                })
                .collect();
            let total: i64 = lines
                .iter()
                .map(|l| l.unit_price_cents * i64::from(l.quantity))
                .sum();
            let sale = build_sale_input(
                &config,
                &ident(),
                &order,
                &lines,
                1,
                &bk("bp"),
                PaymentType::Cash,
                total,
                0,
                None,
            );
            assert_eq!(sale.transaction.transaction_total, eur(total));
            for l in &sale.transaction.transaction_lines {
                assert_eq!(
                    l.line_total, l.main_product.vats[0].price,
                    "the line's VAT price is its total"
                );
            }
            check(&serde_json::to_value(&sale).unwrap(), "sale", &mut bad);
            let pre_bill = build_pre_bill_input(&config, &ident(), &order, &lines, 1, &bk("bp"));
            check(
                &serde_json::to_value(&pre_bill).unwrap(),
                "preBill",
                &mut bad,
            );
        }
        assert!(
            bad.is_empty(),
            "{} amounts with float noise, e.g. {:?}",
            bad.len(),
            &bad[..bad.len().min(5)]
        );
    }

    #[test]
    fn impossible_quantities_saturate_instead_of_overflowing() {
        let line = |quantity: i32| OrderLine {
            id: 1,
            order_id: 1,
            menu_item_id: 1,
            quantity,
            unit_price_cents: i64::MAX / 2,
            vat_code: VatCode::A,
            name: "x".to_string(),
            modifiers_json: None,
            created_at: chrono::Utc::now(),
            department_id: "1".to_string(),
            department_name: "d".to_string(),
            weight_grams: None,
            weighed_amount_cents: None,
        };
        // Neither the product nor the sum nor the negation may panic.
        let t = build_transaction(
            &[line(i32::MAX), line(i32::MAX), line(i32::MIN)],
            NegQuantityReason::Correction,
        );
        assert_eq!(t.transaction_lines.len(), 3);
        assert_eq!(line(i32::MIN).quantity.saturating_neg(), i32::MAX);
    }

    #[test]
    fn a_price_times_a_quantity_is_exact() {
        let config = test_config();
        let lines = vec![OrderLine {
            id: 1,
            order_id: 1,
            menu_item_id: 1,
            quantity: 3,
            unit_price_cents: 110,
            vat_code: VatCode::A,
            name: "Eau".to_string(),
            modifiers_json: None,
            created_at: chrono::Utc::now(),
            department_id: "1".to_string(),
            department_name: "Boissons".to_string(),
            weight_grams: None,
            weighed_amount_cents: None,
        }];
        let sale = build_sale_input(
            &config,
            &ident(),
            &test_order(),
            &lines,
            1,
            &bk("bp"),
            PaymentType::Cash,
            330,
            0,
            None,
        );
        let json = serde_json::to_string(&sale).unwrap();
        assert!(json.contains("\"lineTotal\":3.3"), "{json}");
        assert!(!json.contains("3.3000000000000003"), "{json}");
    }

    #[test]
    fn vat_code_to_label_maps_every_code() {
        for (code, label) in [
            (VatCode::A, VatLabel::A),
            (VatCode::B, VatLabel::B),
            (VatCode::C, VatLabel::C),
            (VatCode::D, VatLabel::D),
            (VatCode::X, VatLabel::X),
        ] {
            assert_eq!(vat_code_to_label(code), label);
        }
    }

    #[test]
    fn order_reference_is_stable_for_the_orders_lifetime() {
        let order = test_order();
        assert_eq!(order_reference(&order), format!("O{}", order.id));
        // Calling twice must yield the identical reference - it ties
        // together every P/pre-bill/N event of one order's lifetime.
        assert_eq!(order_reference(&order), order_reference(&order));
    }

    fn transfer_json(changes: &crate::price_change::LineChanges) -> serde_json::Value {
        let input = build_cost_center_change_input(
            &test_config(),
            &ident(),
            &test_order(),
            &test_lines(),
            changes,
            1,
            5,
            7,
            &bk("bp"),
        );
        serde_json::to_value(&input).unwrap()
    }

    #[test]
    fn a_transfer_takes_the_lines_off_one_table_and_puts_them_on_the_other() {
        let v = transfer_json(&std::collections::BTreeMap::default());
        assert_eq!(v["ticketMedium"], "NONE");
        assert_eq!(v["employeeId"], "00000000029");
        let (from, to) = (&v["transfer"]["from"], &v["transfer"]["to"]);
        assert_eq!(from.as_array().unwrap().len(), 1);
        assert_eq!(to.as_array().unwrap().len(), 1);
        assert_eq!(from[0]["costCenter"]["id"], "T01");
        assert_eq!(to[0]["costCenter"]["id"], "T05");
        assert_eq!(from[0]["costCenter"]["type"], "TABLE");
        // One reference for the whole order, on both sides.
        assert_eq!(from[0]["costCenter"]["reference"], "O1");
        assert_eq!(to[0]["costCenter"]["reference"], "O1");

        let f = &from[0]["transaction"]["transactionLines"][0];
        let t = &to[0]["transaction"]["transactionLines"][0];
        assert_eq!(f["mainProduct"]["quantity"], -2.0);
        assert_eq!(f["mainProduct"]["negQuantityReason"], "COST_CENTER_CHANGE");
        assert_eq!(f["mainProduct"]["vats"][0]["price"], -25.0);
        assert_eq!(f["lineTotal"], -25.0);
        assert_eq!(from[0]["transaction"]["transactionTotal"], -25.0);
        assert_eq!(t["mainProduct"]["quantity"], 2.0);
        assert!(t["mainProduct"].get("negQuantityReason").is_none());
        assert_eq!(t["lineTotal"], 25.0);
        assert_eq!(to[0]["transaction"]["transactionTotal"], 25.0);
        // Same product on both sides.
        assert_eq!(f["mainProduct"]["productId"], t["mainProduct"]["productId"]);
        assert_eq!(f["mainProduct"]["unitPrice"], t["mainProduct"]["unitPrice"]);
    }

    #[test]
    fn a_transfer_never_writes_a_negative_zero() {
        let v = transfer_json(&std::collections::BTreeMap::default());
        let json = v.to_string();
        assert!(!json.contains("-0.0"), "{json}");
    }

    #[test]
    fn a_transfer_carries_the_price_changes_negated_on_the_from_side() {
        use crate::price_change::{LineChange, LineChanges};
        let change = LineChange {
            grouping_id: 3,
            id: "promo".to_string(),
            name: "Promo -10 %".to_string(),
            scope: PriceChangeScope::Event,
            change_type: PriceChangeType::Public,
            amount_cents: -250,
        };
        let mut changes = LineChanges::new();
        changes.insert(1, vec![change]);
        let v = transfer_json(&changes);
        let from = &v["transfer"]["from"][0]["transaction"];
        let to = &v["transfer"]["to"][0]["transaction"];
        let pf = &from["transactionLines"][0]["mainProduct"]["vats"][0]["priceChanges"][0];
        let pt = &to["transactionLines"][0]["mainProduct"]["vats"][0]["priceChanges"][0];
        assert_eq!(pt["amount"], -2.5);
        assert_eq!(pf["amount"], 2.5);
        for key in ["id", "name", "scope", "type", "groupingId"] {
            assert_eq!(pf[key], pt[key], "{key}");
        }
        assert_eq!(pt["groupingId"], 3);
        assert_eq!(to["transactionLines"][0]["lineTotal"], 22.5);
        assert_eq!(from["transactionLines"][0]["lineTotal"], -22.5);
        assert_eq!(to["transactionTotal"], 22.5);
        assert_eq!(from["transactionTotal"], -22.5);
    }
}
