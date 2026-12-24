//! The records and enums Kotlin sees. They mirror `pos_lan_types`, without
//! any token.

use std::collections::HashMap;
use std::fmt;

use pos_lan_types as wire;
use serde::{Deserialize, Serialize};

use crate::error::ErrorView;

/// A record with the fields of its wire type.
macro_rules! mirror {
    ($(#[$doc:meta])* $name:ident { $($field:ident: $ty:ty),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
        pub struct $name { $(pub $field: $ty),* }

        impl From<wire::$name> for $name {
            fn from(w: wire::$name) -> Self {
                Self { $($field: w.$field.convert()),* }
            }
        }
    };
}

/// An enum with the unit variants of its wire type.
macro_rules! mirror_enum {
    ($(#[$doc:meta])* $name:ident { $($variant:ident),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
        pub enum $name { $($variant),* }

        impl From<wire::$name> for $name {
            fn from(w: wire::$name) -> Self {
                match w { $(wire::$name::$variant => Self::$variant),* }
            }
        }
    };
}

/// `Into`, also through `Vec` and `Option`.
trait Convert<T> {
    fn convert(self) -> T;
}
impl<T, U: From<T>> Convert<U> for T {
    fn convert(self) -> U {
        self.into()
    }
}
/// A list, converted item by item.
fn list<T, U: From<T>>(items: Vec<T>) -> Vec<U> {
    items.into_iter().map(U::from).collect()
}

// ── Device and session ──

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DeviceInfo {
    /// `None` when Android refuses the serial number: the manager types it.
    pub hardware_id: Option<String>,
    pub model: String,
    pub app_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Phase {
    Unpaired,
    LoggedOut { till_name: String },
    LoggedIn { user: UserView },
}

mirror_enum!(StaffRole {
    Waiter,
    Cashier,
    Admin
});
mirror!(
    /// `staff_id` is only valid until the till restarts.
    StaffMember { staff_id: String, name: String, role: StaffRole }
);

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UserView {
    pub name: String,
    pub role: StaffRole,
    pub can_charge: bool,
    /// The app locks itself after this.
    pub idle_lock_seconds: u32,
}

mirror_enum!(Provider {
    None,
    Simulator,
    WorldlineTap
});

/// The till and this device, for the account sheet and the payment button.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StatusView {
    pub till_name: String,
    pub device_name: String,
    pub hardware_id: String,
    pub training: bool,
    /// Display only: it never disables a button.
    pub fdm_connected: bool,
    pub provider: Provider,
    pub accept_unvalidated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ClientEvent {
    TablesChanged,
    MenuChanged,
    Link {
        online: bool,
        fdm_connected: bool,
        training: bool,
    },
    /// Read it again with `payment`.
    PaymentChanged {
        reference: String,
    },
    SessionExpired,
    Unpaired,
    Closed,
}

// ── Menu ──

mirror!(
    /// `name` is the till's text; `fr` and `zh` only help the reader.
    Names { name: String, fr: Option<String>, zh: Option<String> }
);
mirror!(OptionItem {
    id: i64,
    names: Names,
    price_cents: i64
});

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OptionGroup {
    pub id: i64,
    pub names: Names,
    pub min: i64,
    pub max: Option<i64>,
    pub options: Vec<OptionItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MenuProduct {
    pub id: i64,
    pub names: Names,
    pub code: Option<String>,
    /// Dine-in price, display only.
    pub price_cents: i64,
    pub sold_out: bool,
    pub groups: Vec<OptionGroup>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MenuCategory {
    pub id: i64,
    pub names: Names,
    pub color: Option<String>,
    pub products: Vec<MenuProduct>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MenuView {
    pub menu_rev: String,
    pub categories: Vec<MenuCategory>,
    /// `name` is the text to use as the note.
    pub quick_notes: Vec<Names>,
    /// The till did not answer: this is the last menu it gave.
    pub stale: bool,
}

impl MenuView {
    pub(crate) fn new(menu: wire::MenuReply, stale: Freshness) -> Self {
        Self {
            menu_rev: menu.menu_rev,
            categories: menu.categories.into_iter().map(category).collect(),
            quick_notes: list(menu.quick_notes),
            stale: stale == Freshness::Stale,
        }
    }
}

/// Whether a view comes from the till now or from this device's memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Freshness {
    Fresh,
    Stale,
}

fn category(c: wire::MenuCategory) -> MenuCategory {
    MenuCategory {
        id: c.id,
        names: c.names.into(),
        color: c.color,
        products: c.products.into_iter().map(product).collect(),
    }
}

fn product(p: wire::MenuProduct) -> MenuProduct {
    MenuProduct {
        id: p.id,
        names: p.names.into(),
        code: p.code,
        price_cents: p.price_cents,
        sold_out: p.sold_out,
        groups: p
            .groups
            .into_iter()
            .map(|g| OptionGroup {
                id: g.id,
                names: g.names.into(),
                min: g.min,
                max: g.max,
                options: list(g.options),
            })
            .collect(),
    }
}

// ── Tables and orders ──

mirror!(Zone {
    letter: String,
    name: Option<String>
});
mirror_enum!(TableBusy {
    OnTill,
    PaymentInProgress,
    PaymentUnknown
});

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TableCard {
    pub number: i32,
    pub label: String,
    pub zone: Option<String>,
    pub order_id: Option<i64>,
    pub total_cents: i64,
    pub line_count: i64,
    pub opened_at: Option<String>,
    pub opened_by_initial: Option<String>,
    pub pre_bill_printed: bool,
    pub busy: Option<TableBusy>,
    /// Articles in this device's draft, 0 without one.
    pub draft_count: u32,
}

impl TableCard {
    pub(crate) fn new(card: wire::TableCard, draft_count: u32) -> Self {
        Self {
            number: card.number,
            label: card.label,
            zone: card.zone,
            order_id: card.order_id,
            total_cents: card.total_cents,
            line_count: card.line_count,
            opened_at: card.opened_at,
            opened_by_initial: card.opened_by_initial,
            pre_bill_printed: card.pre_bill_printed,
            busy: card.busy.map(TableBusy::from),
            draft_count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TablesView {
    pub tables_rev: String,
    pub zones: Vec<Zone>,
    pub tables: Vec<TableCard>,
    /// The till did not answer: the time of this last known plan.
    pub stale_since: Option<String>,
}

impl TablesView {
    pub(crate) fn new(
        reply: wire::TablesReply,
        drafts: &HashMap<i32, u32>,
        stale_since: Option<String>,
    ) -> Self {
        Self {
            tables_rev: reply.tables_rev,
            zones: list(reply.zones),
            tables: reply
                .tables
                .into_iter()
                .map(|card| {
                    let count = drafts.get(&card.number).copied().unwrap_or_default();
                    TableCard::new(card, count)
                })
                .collect(),
            stale_since,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TableView {
    pub card: TableCard,
    pub order: Option<OrderView>,
    pub draft: DraftView,
    /// What is on the table with the draft: the till's total and the draft's
    /// estimate.
    pub table_estimate_cents: i64,
    /// The payment of this table that is not finished.
    pub payment: Option<PaymentView>,
    /// The till did not answer: `card` is the last known, `order` is empty.
    pub stale: bool,
}

mirror!(OrderLineView {
    line_id: i64,
    product_id: i64,
    name: String,
    quantity: i32,
    options: Vec<String>,
    note: Option<String>,
    total_cents: i64,
});

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OrderView {
    pub order_id: i64,
    pub table_number: i32,
    pub label: String,
    pub lines: Vec<OrderLineView>,
    pub total_cents: i64,
    /// Approved card payments not yet in a sale.
    pub paid_cents: i64,
    pub due_cents: i64,
    /// Lines the FDM has not signed yet.
    pub unregistered: bool,
}

impl From<wire::OrderView> for OrderView {
    fn from(o: wire::OrderView) -> Self {
        Self {
            order_id: o.order_id,
            table_number: o.table_number,
            label: o.label,
            lines: list(o.lines),
            total_cents: o.total_cents,
            paid_cents: o.paid_cents,
            due_cents: o.due_cents,
            unregistered: o.unregistered,
        }
    }
}

// ── Drafts ──

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NewLine {
    pub product_id: i64,
    pub quantity: i32,
    /// The same option several times counts as many choices.
    pub option_ids: Vec<i64>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DraftLine {
    /// Names the line in `draft_set_quantity` and `draft_set_note`.
    pub key: String,
    pub product_id: i64,
    pub names: Names,
    pub code: Option<String>,
    pub category: Option<Names>,
    pub quantity: i32,
    pub option_ids: Vec<i64>,
    pub options: Vec<Names>,
    pub note: Option<String>,
    /// Estimate: the till computes the price.
    pub total_cents: i64,
    /// Sold out, or no longer on the menu.
    pub sold_out: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DraftView {
    pub table: i32,
    pub lines: Vec<DraftLine>,
    pub estimate_cents: i64,
    pub state: DraftState,
}

/// The last two lock the draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DraftState {
    Editing,
    Sending,
    /// The till did not answer: resent by itself for 5 minutes, then by
    /// `draft_send`.
    Unconfirmed,
}

mirror_enum!(SlipState {
    Printed,
    NothingToPrint,
    NoPrinter,
    Failed
});

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SendView {
    pub order: OrderView,
    /// The FDM signed the lines.
    pub registered: bool,
    /// Why it did not, when `registered` is false.
    pub pending: Option<ErrorView>,
    pub kitchen_slip: SlipState,
}

impl From<wire::SendReply> for SendView {
    fn from(reply: wire::SendReply) -> Self {
        let pending = match reply.registered {
            wire::Registration::Signed => None,
            wire::Registration::Pending { code } => Some(code.into()),
        };
        Self {
            order: reply.order.into(),
            registered: pending.is_none(),
            pending,
            kitchen_slip: reply.kitchen_slip.into(),
        }
    }
}

// ── Payments ──

/// The Android intent that opens the payment app.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppLaunch {
    pub action: String,
    /// The app's own package when `None`.
    pub package: Option<String>,
    pub extras: HashMap<String, String>,
}

impl From<pos_softpos::AppLaunch> for AppLaunch {
    fn from(launch: pos_softpos::AppLaunch) -> Self {
        Self {
            action: launch.action,
            package: launch.package,
            extras: launch.extras.into_iter().collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PaymentView {
    pub reference: String,
    pub table: i32,
    pub order_id: i64,
    pub amount_cents: i64,
    pub step: PaymentStep,
    pub message: Option<ErrorView>,
    /// The VAT ticket still to print.
    pub ticket_job: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PaymentStep {
    /// The till has not confirmed. `payment_start` asks again.
    Requested,
    ReadyToLaunch,
    InPaymentApp,
    /// Launch what `payment_recover` returns.
    NeedsRecovery,
    /// The result is known here, the till has not acknowledged it.
    Reporting {
        approved: bool,
    },
    /// Charged; the till cannot sign the sale yet.
    WaitingForSale,
    Signed,
    /// Charged; lines were added meanwhile.
    Remaining {
        due_cents: i64,
    },
    Declined,
    Cancelled,
    /// The card may have been charged: do not charge again.
    Unknown,
    /// The payment app was never opened.
    NotCharged,
    /// Charged; the manager finishes at the till.
    FinishAtTill,
}

// ── Printing ──

#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PrintJob {
    pub id: String,
    pub kind: PrintKind,
    pub escpos: Vec<u8>,
    pub state: PrintState,
    pub table_label: String,
    pub amount_cents: i64,
    /// Only in the answer of `pre_bill`: the lines it sent to the kitchen.
    pub kitchen_slip: Option<SlipState>,
}

impl fmt::Debug for PrintJob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PrintJob")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("escpos_bytes", &self.escpos.len())
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PrintKind {
    PreBill,
    VatTicket,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PrintState {
    Waiting,
    /// `print_starting` without an end: ask whether the paper came out. A job
    /// being printed right now reads the same.
    Unsure,
}
