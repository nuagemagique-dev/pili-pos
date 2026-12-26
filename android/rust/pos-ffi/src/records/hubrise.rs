//! Records of the online orders facade (PD56): the online-order board, the link status and the
//! signing of online orders.
//!
//! Owner: the `hubrise` domain (engine modules hubrise, webshop). Each type mirrors an engine type:
//! same field names, same serde attributes, `deny_unknown_fields` on records. Shared types
//! (`CheckoutResult`, `PaymentPart`, `TicketDeliveryRequest`, `VatCode`) come from [`super::common`].
//!
//! Types of the T4 table defined here: `AcceptChoices`, `AcceptFrom`, `AcceptRequest`,
//! `AcceptResult`, `Attention`, `Backlog`, `CancelRequest`, `CatalogExportOutcome`, `CatalogIssue`,
//! `CatalogSyncOutcome`, `CatalogSyncStatus`, `RefusedChange`, `WaitingEntry`, `PublishState` (the
//! menu sync, engine module `menu_sync`), `Channel`, `ExtraLabel`, `HandoverRequest`, `LineDiscount`, `LineKind`, `OnlineOrdersStatus`,
//! `PatchStatusRequest`, `PiliApiHealth`, `RefundRequest` (the webshop one), `ResolvedLine`,
//! `SetConfirmedTimeRequest`, `Warning`, `WebshopOption`, `WebshopOrderItem`, `WebshopOrderSummary` and
//! `WebshopState`. No type outside the table is needed.
//!
//! `Value`, chrono and unsigned fields do not occur in these types.

use super::common::{CheckoutResult, PaymentPart, TicketDeliveryRequest, VatCode};
use crate::error::PosError;

// ───────────────────────────── Online orders board ─────────────────────────────

/// `pos_engine::commands::online_options::WebshopOption`: one option of an online order's item.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct WebshopOption {
    /// As the order has it; without its own "sans" when `removed`.
    pub name: String,
    /// The menu's Chinese for it, when there is one.
    pub name_zh: Option<String>,
    /// How many times it was taken for one unit of the item, at least 1.
    pub quantity: i64,
    /// Taken out by the customer: never to be shown as an ordered option.
    pub removed: bool,
}

/// `pos_engine::commands::hubrise::WebshopOrderItem`: one line of an online order, flattened for
/// the board.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct WebshopOrderItem {
    pub product_name: String,
    pub quantity: i64,
    pub unit_price_cents: i64,
    pub line_total_cents: i64,
    /// The options of the item, those the customer took out included; empty when it has none.
    pub options: Vec<WebshopOption>,
    pub customer_notes: Option<String>,
    /// Chinese name of the menu product whose French name matches, when there is one.
    pub product_name_zh: Option<String>,
}

/// `pos_engine::commands::hubrise::WebshopOrderSummary`: an online order kept locally, for the
/// board.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct WebshopOrderSummary {
    pub id: i64,
    pub hubrise_order_id: Option<String>,
    /// The number the customer and the driver know.
    pub order_number: Option<String>,
    pub status: String,
    pub hubrise_status: Option<String>,
    pub source: String,
    pub service_type: Option<String>,
    pub total_cents: i64,
    pub created_at: String,
    pub items: Vec<WebshopOrderItem>,
    /// The customer's comment and delivery notes, without the extras, the cash and the code.
    pub customer_notes: Option<String>,
    pub customer_name: Option<String>,
    /// The customer's number on a webshop order, the platform's support on a platform's.
    #[uniffi(default = None)]
    pub customer_phone: Option<String>,
    /// The code to give when calling the platform's support.
    #[uniffi(default = None)]
    pub phone_access_code: Option<String>,
    /// What the customer asked for with the order (chopsticks, sauce).
    #[uniffi(default = [])]
    pub extras: Vec<ExtraLabel>,
    /// What the customer pays with, on an order still to be paid in cash.
    #[uniffi(default = None)]
    pub cash_tendered_cents: Option<i64>,
    /// The change to prepare for it.
    #[uniffi(default = None)]
    pub cash_change_cents: Option<i64>,
    /// `HubRise` `confirmed_time` (RFC 3339).
    pub confirmed_time: Option<String>,
    /// The time the customer asked for (RFC 3339); `None` for as soon as possible.
    pub requested_time: Option<String>,
    pub customer_address_1: Option<String>,
    pub customer_address_2: Option<String>,
    pub customer_postal_code: Option<String>,
    pub customer_city: Option<String>,
    /// When the platform gives up on the order if nobody answers (RFC 3339).
    #[uniffi(default = None)]
    pub answer_by: Option<String>,
    /// The times to choose from before accepting; `None` when the source takes no other.
    #[uniffi(default = None)]
    pub accept_choices: Option<AcceptChoices>,
    /// The minutes "Retarder" may add; empty when it is not possible.
    #[uniffi(default = [])]
    pub delay_choices: Vec<i64>,
    /// Whether a manager may cancel the accepted order.
    #[uniffi(default = false)]
    pub can_cancel: bool,
    /// The kitchen slip of an order in hand did not come out.
    #[uniffi(default = false)]
    pub kitchen_slip_missing: bool,
    /// How the order resolved against the menu and where it stands fiscally; `None` for rows
    /// stored before migration 22.
    pub webshop: Option<WebshopState>,
}

/// `pos_hubrise::pili_fields::ExtraLabel`: one extra, in the languages of the staff.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct ExtraLabel {
    pub name: String,
    pub name_zh: String,
    pub name_en: String,
}

/// `pos_engine::commands::online_times::AcceptFrom`: from when the minutes count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum AcceptFrom {
    Now,
    /// The time the order already has: 0 keeps it.
    Promised,
}

/// `pos_engine::commands::online_times::AcceptChoices`: the times beside "Accepter".
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct AcceptChoices {
    pub from: AcceptFrom,
    pub minutes: Vec<i64>,
    /// The one "Accepter" sends when nobody chooses.
    pub proposed: i64,
}

/// `pos_hubrise::webshop::WebshopState`: the stored state of an online order.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct WebshopState {
    pub order_id: i64,
    pub hubrise_order_id: String,
    pub channel: String,
    pub channel_kind: Option<String>,
    pub service_type: Option<String>,
    pub payment_mode: Option<String>,
    pub payment_type: Option<String>,
    pub fiscal_state: String,
    pub resolution: String,
    pub attention: Vec<Attention>,
    pub warnings: Vec<Warning>,
    pub lines: Vec<ResolvedLine>,
}

/// `pos_hubrise::webshop::Attention`: why an order cannot be accepted as it is.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Enum)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Attention {
    /// No channel row for the order's channel.
    UnknownChannel {
        channel: String,
    },
    MissingServiceType,
    NoItems,
    /// An item without `sku_ref`: nothing to match in the menu.
    ItemWithoutRef {
        name: String,
    },
    /// No active product with that key: the catalog may be behind.
    UnknownProduct {
        sku_ref: String,
    },
    UnknownOption {
        sku_ref: String,
        option_ref: String,
    },
    UnknownCharge {
        charge_ref: String,
    },
    /// A quantity that is not a whole number.
    FractionalQuantity {
        sku_ref: String,
    },
    SoldByWeight {
        sku_ref: String,
    },
    /// A price `HubRise` sent that is not euro cents.
    BadPrice {
        at: String,
    },
    /// The order's VAT rate disagrees with the POS menu's label.
    VatMismatch {
        at: String,
        order: String,
        menu: VatCode,
    },
    /// A discount larger than the products it applies to.
    Discount {
        name: String,
    },
    /// The lines do not add up to the order total.
    TotalMismatch {
        total_cents: i64,
        lines_cents: i64,
    },
    /// Neither fully paid online nor unpaid / cash only.
    PaymentUnclear {
        paid_cents: i64,
        total_cents: i64,
    },
    /// `HubRise` changed what was sold after the POS signed it.
    ChangedAfterSigning,
}

/// `pos_hubrise::webshop::Warning`: worth showing, not blocking.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Enum)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Warning {
    /// Charged another price than the catalog's (platform markup).
    PriceDiffers {
        at: String,
        catalog_cents: i64,
        charged_cents: i64,
    },
}

/// `pos_hubrise::webshop::LineKind`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, uniffi::Enum,
)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    Product,
    Charge,
}

/// `pos_hubrise::webshop::ResolvedLine`: a line to sign (menu product, printed name, charged price
/// and the menu's VAT label).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct ResolvedLine {
    pub kind: LineKind,
    pub menu_item_id: i64,
    pub name: String,
    pub quantity: i64,
    pub unit_price_cents: i64,
    pub vat_code: VatCode,
    pub department_id: String,
    pub department_name: String,
    /// The order's discounts, each spread over the product lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub discounts: Vec<LineDiscount>,
}

/// `pos_hubrise::webshop::LineDiscount`: a line's share of an order discount.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct LineDiscount {
    /// The discount's rank in the order, from 1.
    pub grouping_id: i32,
    pub id: String,
    pub name: String,
    /// Negative.
    pub amount_cents: i64,
}

/// `pos_engine::commands::hubrise::PatchStatusRequest`: a status change staff set from the board.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct PatchStatusRequest {
    pub hubrise_order_id: String,
    pub new_status: String,
}

/// `pos_engine::commands::hubrise::SetConfirmedTimeRequest`: a new ready-at time for an order.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct SetConfirmedTimeRequest {
    pub hubrise_order_id: String,
    /// RFC 3339 UTC timestamp ("2026-04-11T11:30:00Z").
    pub confirmed_time: String,
}

// ───────────────────────────── Status, catalog, channels ─────────────────────────────

/// `pos_pili_api::sync_state::Health`: the pull cursor, the last good answer and error of the
/// pili-api link, and the last catalog export.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct PiliApiHealth {
    pub order_seq: i64,
    pub last_ok_at: Option<String>,
    pub last_error: Option<String>,
    pub auth_error_at: Option<String>,
    pub catalog_exported_at: Option<String>,
    pub catalog_version: Option<String>,
    pub catalog_export_error: Option<String>,
}

/// `pos_hubrise::outbox::Backlog`: rows waiting to be sent, and rows parked on an error.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct Backlog {
    pub pending: i64,
    pub parked: i64,
}

/// `pos_engine::commands::hubrise::OnlineOrdersStatus`: what the status lights and the settings
/// panel show about the online orders link.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct OnlineOrdersStatus {
    /// The installation has a `pili_api` section.
    pub configured: bool,
    /// pili-api refused the token since the last good answer.
    pub auth_error: bool,
    pub sync: PiliApiHealth,
    pub outbox: Backlog,
    pub outbox_error: Option<String>,
    /// Orders pili-api sent that the POS could not read or store.
    pub failed_orders: i64,
    /// Online orders still waiting for staff after 5 minutes.
    pub stale_orders: i64,
}

/// A count of the engine (`usize`) as the record's `i64`.
pub(crate) fn count(n: usize) -> Result<i64, PosError> {
    i64::try_from(n).map_err(|e| {
        let detail = format!("contract: count {n}: {e}");
        tracing::error!(%detail, "FFI contract failure");
        PosError::Internal { detail }
    })
}

/// `pos_hubrise::webshop::Channel`: how a `HubRise` channel is signed (Settings).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    pub channel: String,
    /// `platform` or `webshop`.
    pub kind: String,
    /// `APP` or `ONLINE`.
    pub payment_type: String,
    /// `include` or `exclude`.
    pub charge_policy: String,
}

// ───────────────────────────── Signing online orders ─────────────────────────────

/// `pos_engine::commands::webshop::AcceptRequest`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct AcceptRequest {
    pub order_id: i64,
    /// The time the customer is told (RFC 3339), sent to `HubRise` with `accepted`.
    #[serde(default)]
    pub confirmed_time: Option<String>,
}

/// `pos_engine::commands::webshop::AcceptResult`: what acceptance did.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct AcceptResult {
    /// `signed_n` (prepaid) or `signed_p` (unpaid, to be collected).
    pub fiscal_state: String,
    pub fiscal_event_id: i64,
    /// The sale, for a prepaid order: its ticket and delivery.
    pub sale: Option<CheckoutResult>,
    /// Whether the kitchen ticket printed.
    pub kitchen_printed: bool,
}

/// `pos_engine::commands::webshop::HandoverRequest`: collect an unpaid online order.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct HandoverRequest {
    pub order_id: i64,
    /// What the customer paid, as at the till.
    pub payments: Vec<PaymentPart>,
    #[serde(default)]
    pub delivery: Option<TicketDeliveryRequest>,
}

/// `pos_engine::commands::webshop::CancelRequest`: cancel an accepted online order at the POS.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct CancelRequest {
    pub order_id: i64,
    /// The manager confirming the cancellation.
    pub employee_insz: String,
    #[serde(default)]
    pub pin: Option<String>,
    /// `out_of_stock`, `too_busy`, `closed`, `customer_request`, or none.
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub delivery: Option<TicketDeliveryRequest>,
}

/// `pos_engine::commands::webshop::RefundRequest`: refund a cancelled, signed online order.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct RefundRequest {
    pub order_id: i64,
    /// The manager confirming the refund.
    pub employee_insz: String,
    #[serde(default)]
    pub delivery: Option<TicketDeliveryRequest>,
}

/// `pos_pili_api::types::CatalogIssue`: a part of the exported catalog pili-api could not take.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct CatalogIssue {
    pub key: Option<String>,
    pub message: String,
}

/// `pos_engine::commands::hubrise::CatalogExportOutcome`: what the manual catalog export sent and
/// what pili-api said of it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct CatalogExportOutcome {
    pub catalog_version: Option<String>,
    pub categories: i64,
    pub products: i64,
    pub issues: Vec<CatalogIssue>,
    pub issue_count: i64,
    /// The publish of the merged catalog this export asked for (none on the first sync).
    pub publish: Option<PublishState>,
}

/// `pos_pili_api::catalog_publish::PublishState`: the last publish of the merged catalog to the
/// order hub a manager asked for (pili-api step 6b).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct PublishState {
    pub request_id: String,
    pub requested_by: String,
    pub requested_at: String,
    /// `sending`, `queued`, `held`, `published` or `failed`.
    pub state: String,
    pub reason: Option<String>,
    pub publish_id: Option<String>,
    pub changes_version: Option<i64>,
    pub published_at: Option<String>,
    pub error: Option<String>,
    pub error_code: Option<String>,
    pub checked_at: Option<String>,
}

/// `pos_pili_api::catalog_status::WaitingEntry`: an entry waiting for a manual link in the
/// dashboard.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct WaitingEntry {
    pub entity: String,
    pub key: String,
    pub name: Option<String>,
    pub message: Option<String>,
}

// ───────────────────────────── Menu sync (contract v1.1, step 4) ─────────────────────────────

/// `pos_engine::commands::menu_sync::CatalogSyncOutcome`: what one "Synchroniser le menu" pass did.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct CatalogSyncOutcome {
    pub baseline_sent: bool,
    pub sent: i64,
    pub applied_remote: i64,
    pub superseded: i64,
    pub invalid: i64,
    pub received: i64,
    pub applied_local: i64,
    pub kept_local: i64,
    pub held: i64,
    pub rejected: i64,
    pub pending: i64,
    /// pili-api already had a menu and the POS merged it in this pass.
    pub snapshot_applied: bool,
    /// Fields of that menu where the POS's later value won.
    pub snapshot_kept_local: i64,
    /// POS entries it did not hold, sent as new entries.
    pub snapshot_pushed_creates: i64,
    /// POS changes held until the owner links their entry in the dashboard.
    pub waiting_link: i64,
    /// The publish this press asked for, as pili-api answered it.
    pub publish: Option<PublishState>,
    /// Why no publish was asked for: `first_sync` or `incomplete`.
    pub publish_skipped: Option<String>,
    /// Where the first sync stands after the pass: `none`, `pending_pull` or `done`.
    pub baseline: String,
    /// The first sync was completed by this pass ("Première synchronisation faite").
    pub first_sync_done: bool,
    /// When the pass did not go through entirely: `hubrise_unreachable` (the network),
    /// `catalog_sync_refused`, `catalog_sync_held` or `catalog_sync_failed`.
    pub error: Option<String>,
    pub error_detail: Option<String>,
}

/// `pos_pili_api::catalog_status::RefusedChange`: one menu change that did not take.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct RefusedChange {
    /// `pos` or `dashboard`.
    pub origin: String,
    pub entity: String,
    pub key: String,
    pub name: Option<String>,
    pub field: String,
    pub value: Option<String>,
    /// `superseded` or `invalid`.
    pub outcome: String,
    pub reason: Option<String>,
    pub at: Option<String>,
}

/// `pos_engine::commands::menu_sync::CatalogSyncStatus`: what the menu sync panel shows.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct CatalogSyncStatus {
    pub configured: bool,
    /// `none`, `pending_pull` or `done`.
    pub baseline: String,
    pub pending: i64,
    pub last_sync_at: Option<String>,
    pub error: Option<String>,
    pub error_detail: Option<String>,
    pub held: i64,
    pub rejected: i64,
    pub refused: Vec<RefusedChange>,
    /// POS changes held until the owner links their entry in the dashboard.
    pub waiting_link: i64,
    pub waiting_keys: Vec<WaitingEntry>,
    /// The last publish of the merged catalog a manager asked for.
    pub publish: Option<PublishState>,
}
