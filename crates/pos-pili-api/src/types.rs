//! The wire types of contract v1. Money is integer cents, times RFC 3339.

use serde::{Deserialize, Serialize};

/// One page of `GET /orders?after=<seq>`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OrdersPage {
    /// Read one by one ([`ExternalOrder`]), so one order the POS cannot
    /// read never holds back the others.
    #[serde(default)]
    pub orders: Vec<serde_json::Value>,
    /// The cursor to store once the page is stored.
    pub next: i64,
    #[serde(default)]
    pub more: bool,
}

/// Where an order comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    TakeawayCom,
    Deliveroo,
    UberEats,
    Webshop,
    #[serde(other)]
    Other,
}

impl Source {
    /// Shown to staff, and the channel (lower-cased) of the POS channel table.
    pub fn label(self) -> &'static str {
        match self {
            Self::TakeawayCom => "Takeaway.com",
            Self::Deliveroo => "Deliveroo",
            Self::UberEats => "Uber Eats",
            Self::Webshop => "Webshop",
            Self::Other => "Other",
        }
    }
}

/// pili-api's view of an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    New,
    Received,
    Accepted,
    InPreparation,
    AwaitingCollection,
    InDelivery,
    Completed,
    Rejected,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceType {
    Delivery,
    Collection,
    EatIn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveredBy {
    Platform,
    Restaurant,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Customer {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub phone_access_code: Option<String>,
    #[serde(default)]
    pub address_1: Option<String>,
    #[serde(default)]
    pub address_2: Option<String>,
    #[serde(default)]
    pub postal_code: Option<String>,
    #[serde(default)]
    pub city: Option<String>,
    #[serde(default)]
    pub delivery_notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemOption {
    #[serde(default)]
    pub group_key: Option<String>,
    #[serde(default)]
    pub group_name: Option<String>,
    /// The full `Choice.key` of the last catalog export.
    #[serde(default)]
    pub option_key: Option<String>,
    pub name: String,
    /// Per option unit.
    #[serde(default)]
    pub price_cents: i64,
    #[serde(default = "one")]
    pub quantity: u32,
    #[serde(default)]
    pub removed: bool,
}

fn string_or_number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => Ok(s),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        other => Err(serde::de::Error::custom(format!("quantity: {other}"))),
    }
}

fn one() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    #[serde(default)]
    pub line_id: Option<String>,
    /// The `Item.key` of the last catalog export; `None` when pili-api
    /// could not match the line.
    #[serde(default)]
    pub item_key: Option<String>,
    pub name: String,
    /// Decimal string (a JSON number is read too), usually a whole number.
    #[serde(deserialize_with = "string_or_number")]
    pub quantity: String,
    /// Per unit, options excluded: the line is (unit price + each option's
    /// price x its quantity) x quantity.
    pub unit_price_cents: i64,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub options: Vec<ItemOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Discount {
    pub name: String,
    #[serde(default, rename = "ref")]
    pub ref_: Option<String>,
    pub amount_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Charge {
    pub name: String,
    /// `charge:<ref>`, the key of a charge item of the catalog export.
    #[serde(default)]
    pub item_key: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    pub amount_cents: i64,
    /// True for the restaurant's own fee (sold, follows the food's VAT);
    /// false for a platform's fee (its turnover, never on the sale).
    #[serde(default = "yes")]
    pub kept_by_restaurant: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentMethod {
    /// Paid before the order reached the restaurant.
    Online,
    /// Collected in cash at handover.
    Cash,
    /// Collected by card at handover.
    Card,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Payment {
    pub method: PaymentMethod,
    #[serde(default)]
    pub name: Option<String>,
    pub amount_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalOrder {
    pub id: String,
    pub seq: i64,
    #[serde(default)]
    pub revision: i64,
    /// The order hub's id of the order, when it came through it: an order
    /// the POS already holds under that id (from before pili-api) is the
    /// same order, never a second one.
    #[serde(default)]
    pub hubrise_id: Option<String>,
    pub source: Source,
    #[serde(default)]
    pub source_ref: Option<String>,
    #[serde(default)]
    pub collection_code: Option<String>,
    pub status: Status,
    #[serde(default)]
    pub service_type: Option<ServiceType>,
    #[serde(default)]
    pub delivered_by: Option<DeliveredBy>,
    pub created_at: String,
    #[serde(default)]
    pub expected_time: Option<String>,
    #[serde(default)]
    pub asap: Option<bool>,
    #[serde(default)]
    pub confirmed_time: Option<String>,
    #[serde(default)]
    pub customer_notes: Option<String>,
    #[serde(default)]
    pub customer: Option<Customer>,
    #[serde(default)]
    pub driver_pickup_url: Option<String>,
    #[serde(default)]
    pub items: Vec<Item>,
    #[serde(default)]
    pub discounts: Vec<Discount>,
    #[serde(default)]
    pub charges: Vec<Charge>,
    #[serde(default)]
    pub payments: Vec<Payment>,
    pub total_cents: i64,
}

/// Body of `PATCH /orders/{id}`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StatusPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmed_time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub pos_order_id: i64,
    pub idempotency_key: String,
}

/// Body of `PUT /catalog`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogExport {
    pub exported_at: String,
    pub pos_sw_version: String,
    pub catalog: pos_catalog::Catalog,
}

/// Answer of `PUT /catalog`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogAccepted {
    #[serde(default)]
    pub catalog_version: Option<String>,
    #[serde(default)]
    pub issues: Vec<CatalogIssue>,
    /// v1.1: the cursor of the change feed after this catalog.
    #[serde(default)]
    pub changes_version: Option<i64>,
    /// v1.1: present when pili-api already had a catalog and turned this
    /// one into per-field changes (how many won, how many lost). Absent
    /// when this `PUT` was the first catalog: the baseline.
    #[serde(default)]
    pub applied: Option<u64>,
    #[serde(default)]
    pub superseded: Option<u64>,
}

/// Answer of `GET /catalog` (v1.1). The catalog stays raw JSON here: step
/// 3 (applying the dashboard's catalog) reads it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CatalogSnapshot {
    #[serde(default)]
    pub catalog_version: Option<String>,
    #[serde(default)]
    pub changes_version: Option<i64>,
    #[serde(default)]
    pub catalog: serde_json::Value,
    /// v1.1 (proposed, D): the instant of each field's last change, keyed
    /// `<entity>:<key>:<field>`. Absent from an older server: the snapshot's
    /// fields then have no instant.
    #[serde(default)]
    pub clocks: std::collections::BTreeMap<String, String>,
}

impl CatalogSnapshot {
    /// The instant pili-api gives for one field, if any.
    pub fn clock(&self, entity: &str, key: &str, field: &str) -> Option<&str> {
        self.clocks
            .get(&format!("{entity}:{key}:{field}"))
            .map(String::as_str)
    }
}

/// One change of `POST /catalog/changes` (v1.1, section 5).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CatalogChange {
    pub change_id: String,
    pub origin: String,
    pub author: String,
    pub entity: String,
    pub key: String,
    pub field: String,
    pub value: serde_json::Value,
    pub changed_at: String,
}

/// Body of `POST /catalog/changes`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogChanges {
    pub changes: Vec<CatalogChange>,
}

/// pili-api's verdict on one change.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogChangeResult {
    pub change_id: String,
    #[serde(default)]
    pub version: Option<i64>,
    /// `applied`, `superseded` or `invalid`.
    pub outcome: String,
    #[serde(default)]
    pub message: Option<String>,
    /// v1.1 (proposed, A): with `superseded` or `invalid`, the value the field
    /// holds on pili-api and the instant of its winning change.
    #[serde(default)]
    pub current: Option<CurrentValue>,
}

/// The winning value of a field on pili-api ([`CatalogChangeResult::current`]).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CurrentValue {
    #[serde(default)]
    pub value: serde_json::Value,
    pub changed_at: String,
}

/// Answer of `POST /catalog/changes`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CatalogChangesAnswer {
    #[serde(default)]
    pub results: Vec<CatalogChangeResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogIssue {
    #[serde(default)]
    pub key: Option<String>,
    pub message: String,
}

/// One change of the feed (`GET /catalog/changes`, v1.1): a change as sent
/// by its origin, with pili-api's `version` and the effective `changed_at`
/// (clamped when it was too far in the future; the original is
/// `origin_changed_at`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FeedChange {
    pub change_id: String,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub author: String,
    pub entity: String,
    pub key: String,
    pub field: String,
    #[serde(default)]
    pub value: serde_json::Value,
    pub changed_at: String,
    #[serde(default)]
    pub origin_changed_at: Option<String>,
    #[serde(default)]
    pub version: Option<i64>,
}

/// Answer of `GET /catalog/changes`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct FeedPage {
    #[serde(default)]
    pub changes: Vec<serde_json::Value>,
    #[serde(default)]
    pub next: Option<i64>,
    #[serde(default)]
    pub more: bool,
}
