//! The protocol between the till and the waiter handhelds.
//!
//! Types, error codes and the pairing QR text only: no I/O. The till side is
//! `pos-lan` over `pos-engine`, the handheld side `pos-handheld`. The
//! contract is frozen in `docs/internal/design/WAITER_HANDHELD_PLAN.md`,
//! sections 2.1 to 2.4.
//!
//! Requests refuse unknown fields; responses ignore them. Amounts are
//! integer cents, times are RFC 3339 UTC, tokens base64url without padding.
//! The types that carry a token, a PIN or the QR secret print `***` for it.

use std::collections::BTreeMap;
use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

pub mod codes;
mod pairing;

pub use pairing::{PairingCode, PairingCodeError};

pub const PROTOCOL: u32 = 1;
pub const DEFAULT_PORT: u16 = 8743;

/// The protocol version, on every request.
pub const HEADER_PROTO: &str = "x-pili-proto";
/// The session token of the logged-in user.
pub const HEADER_SESSION: &str = "x-pili-session";
/// Largest request body.
pub const MAX_BODY_BYTES: usize = 64 * 1024;
/// Most lines of one [`SendRequest`].
pub const MAX_SEND_LINES: usize = 100;

/// Random bytes as they travel: base64url without padding.
pub fn encode_token(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// The bytes of [`encode_token`], `None` when `text` is not base64url.
pub fn decode_token(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).ok()
}

// ── Pairing ──

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairRequest {
    pub secret: String,
    /// `[A-Za-z0-9._:-]{4,64}`; becomes the fiscal deviceId.
    pub hardware_id: String,
    pub hardware_id_source: HardwareIdSource,
    pub model: String,
    pub app_version: String,
}

impl fmt::Debug for PairRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairRequest")
            .field("secret", &"***")
            .field("hardware_id", &self.hardware_id)
            .field("hardware_id_source", &self.hardware_id_source)
            .field("model", &self.model)
            .field("app_version", &self.app_version)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardwareIdSource {
    /// Read from the device.
    Device,
    /// Typed by the manager from the label of the device.
    Typed,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairReply {
    pub device_id: i64,
    pub device_token: String,
    pub device_name: String,
    pub till_name: String,
}

impl fmt::Debug for PairReply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairReply")
            .field("device_id", &self.device_id)
            .field("device_token", &"***")
            .field("device_name", &self.device_name)
            .field("till_name", &self.till_name)
            .finish()
    }
}

// ── Status, staff, login ──

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusReply {
    pub server_time: String,
    pub till_name: String,
    pub training: bool,
    /// The cached status, for display only.
    pub fdm_connected: bool,
    pub payment: PaymentSetup,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentSetup {
    pub provider: Provider,
    pub accept_unvalidated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    None,
    Simulator,
    WorldlineTap,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffReply {
    pub staff: Vec<StaffMember>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffMember {
    /// Opaque and only valid until the server restarts; never the INSZ.
    pub staff_id: String,
    pub name: String,
    pub role: StaffRole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StaffRole {
    /// The "Apprenti" profile: cannot charge.
    Waiter,
    Cashier,
    Admin,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoginRequest {
    pub staff_id: String,
    pub pin: String,
}

impl fmt::Debug for LoginRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginRequest")
            .field("staff_id", &self.staff_id)
            .field("pin", &"***")
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginReply {
    pub session_token: String,
    pub name: String,
    pub role: StaffRole,
    pub can_charge: bool,
    /// The handheld locks itself after this.
    pub idle_lock_seconds: u32,
}

impl fmt::Debug for LoginReply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginReply")
            .field("session_token", &"***")
            .field("name", &self.name)
            .field("role", &self.role)
            .field("can_charge", &self.can_charge)
            .field("idle_lock_seconds", &self.idle_lock_seconds)
            .finish()
    }
}

/// Done, nothing to say: `{}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ack {}

// ── Changes ──

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangesReply {
    pub tables_rev: String,
    pub menu_rev: String,
    pub server_time: String,
    /// Cached status, for display only.
    pub fdm_connected: bool,
    pub training: bool,
}

// ── Menu ──

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuReply {
    pub menu_rev: String,
    pub categories: Vec<MenuCategory>,
    /// `name` is the text sent as the note; `zh` only helps the reader.
    pub quick_notes: Vec<Names>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Names {
    pub name: String,
    pub fr: Option<String>,
    pub zh: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuCategory {
    pub id: i64,
    pub names: Names,
    pub color: Option<String>,
    pub products: Vec<MenuProduct>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuProduct {
    pub id: i64,
    pub names: Names,
    pub code: Option<String>,
    /// Dine-in price, display only.
    pub price_cents: i64,
    pub sold_out: bool,
    pub groups: Vec<OptionGroup>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionGroup {
    pub id: i64,
    pub names: Names,
    pub min: i64,
    pub max: Option<i64>,
    pub options: Vec<OptionItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionItem {
    pub id: i64,
    pub names: Names,
    pub price_cents: i64,
}

// ── Tables and orders ──

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TablesReply {
    pub tables_rev: String,
    pub zones: Vec<Zone>,
    pub tables: Vec<TableCard>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Zone {
    pub letter: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableBusy {
    OnTill,
    PaymentInProgress,
    PaymentUnknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableOrderReply {
    pub table: TableCard,
    pub order: Option<OrderView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderView {
    pub order_id: i64,
    pub table_number: i32,
    pub label: String,
    pub lines: Vec<OrderLineView>,
    pub total_cents: i64,
    /// Approved card payments not yet in a sale.
    pub paid_cents: i64,
    /// The total less what is paid.
    pub due_cents: i64,
    /// Lines the FDM has not signed yet.
    pub unregistered: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderLineView {
    pub line_id: i64,
    pub product_id: i64,
    pub name: String,
    pub quantity: i32,
    pub options: Vec<String>,
    pub note: Option<String>,
    pub total_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendRequest {
    /// UUID; a repeat with the same id has no second effect.
    pub request_id: String,
    pub table_number: i32,
    /// At most [`MAX_SEND_LINES`]; empty only signs what is still unsigned.
    pub lines: Vec<NewLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewLine {
    pub product_id: i64,
    pub quantity: i32,
    pub option_ids: Vec<i64>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendReply {
    pub order: OrderView,
    pub registered: Registration,
    pub kitchen_slip: SlipState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Registration {
    Signed,
    /// The lines are on the order, the FDM has not signed them.
    Pending {
        code: ErrorBody,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlipState {
    Printed,
    NothingToPrint,
    NoPrinter,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestStatusReply {
    pub state: RequestState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestState {
    Unknown,
    InProgress,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreBillRequest {
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreBillReply {
    pub document: Document,
    pub kitchen_slip: SlipState,
    pub order: OrderView,
}

/// A ticket formatted by the till, ready for the 58 mm printer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    /// Standard base64 with padding.
    pub escpos_base64: String,
}

impl Document {
    pub fn from_escpos(bytes: &[u8]) -> Self {
        Self {
            escpos_base64: STANDARD.encode(bytes),
        }
    }

    /// The printer bytes, `None` when the text is not base64.
    pub fn escpos(&self) -> Option<Vec<u8>> {
        STANDARD.decode(&self.escpos_base64).ok()
    }
}

// ── Payments ──

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntentRequest {
    /// UUID v4.
    pub reference: String,
    pub order_id: i64,
    pub expected_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentReply {
    pub reference: String,
    pub amount_cents: i64,
    pub payment: PaymentSetup,
    pub language: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultRequest {
    pub result: CardResult,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
pub enum CardResult {
    Approved {
        amount_cents: i64,
        card_type: CardType,
        brand: Option<String>,
        provider_reference: Option<String>,
        authorisation_code: Option<String>,
        /// The last 4 digits only.
        masked_pan: Option<String>,
    },
    Declined {
        reason: String,
    },
    Cancelled,
    /// The payment app was never opened. Only allowed from the `ready` state.
    NotSent {
        detail: String,
    },
    Unknown {
        detail: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardType {
    Debit,
    Credit,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentReply {
    pub reference: String,
    pub status: PaymentStatus,
    pub amount_cents: i64,
    pub sale: SaleState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentStatus {
    Sent,
    Approved,
    Declined,
    Cancelled,
    Unknown,
    NotSent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SaleState {
    /// The payment is not approved.
    NotNeeded,
    Signed {
        event_id: i64,
        ticket: Document,
        already_printed: bool,
    },
    /// Retry the same call.
    Pending { code: ErrorBody },
    /// The till added lines meanwhile.
    Remaining { due_cents: i64 },
    /// Finish at the till.
    Blocked { code: ErrorBody },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrintedRequest {
    pub printed_at: String,
}

/// `already_printed`: the original came out at the till, drop the job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketClaimReply {
    pub already_printed: bool,
}

// ── Errors ──

/// The body of every refusal. Shown, its text is `code|k=v|k=v`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    /// A code of [`codes::ALL`] or [`codes::PASSTHROUGH`].
    pub code: String,
    pub params: BTreeMap<String, String>,
}

impl ErrorBody {
    /// `code` without parameters.
    pub fn new(code: &str) -> Self {
        Self {
            code: code.to_string(),
            params: BTreeMap::new(),
        }
    }

    /// The same error with one more parameter.
    #[must_use]
    pub fn with(mut self, name: &str, value: impl fmt::Display) -> Self {
        self.params.insert(name.to_string(), value.to_string());
        self
    }

    /// The error of an engine command: `code|k=v|k=v`, or a text starting
    /// with `FDM` ([`codes::FDM`], the text in `detail`).
    ///
    /// Any other text becomes [`codes::INTERNAL`] without its detail: the
    /// caller logs `text`, the client never sees it.
    pub fn from_engine(text: &str) -> Self {
        let text = text.trim();
        if text.starts_with("FDM") {
            return Self::new(codes::FDM).with("detail", text);
        }
        let mut parts = text.split('|');
        let code = parts.next().unwrap_or_default();
        if !codes::is_known(code) {
            return Self::new(codes::INTERNAL);
        }
        Self {
            code: code.to_string(),
            params: parts
                .filter_map(|part| part.split_once('='))
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
        }
    }
}

impl fmt::Display for ErrorBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.code)?;
        for (name, value) in &self.params {
            write!(f, "|{name}={value}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ErrorBody {}
