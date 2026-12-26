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
    /// For a platform's order, the number of the platform's support.
    #[serde(default)]
    pub phone: Option<String>,
    /// The code to give when calling that support; never a door code.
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
    /// Everything the customer said, the extras and the change to prepare
    /// included (in English, for a POS that does not read the fields below).
    #[serde(default)]
    pub customer_notes: Option<String>,
    /// The customer's comment alone.
    #[serde(default)]
    pub customer_comment: Option<String>,
    #[serde(default)]
    pub extras: Vec<pos_hubrise::pili_fields::Extra>,
    /// The amount a cash customer pays with.
    #[serde(default)]
    pub cash_tendered_cents: Option<i64>,
    /// Whether `cancelled` is taken once the order is accepted.
    #[serde(default)]
    pub can_cancel: bool,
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

/// Body of `PUT /catalog`. The POS writes it itself
/// ([`crate::catalog::push`]) so it knows the exact bytes of the `catalog`
/// member, whose SHA-256 pili-api answers (`catalog_sha256`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogExport {
    /// A UUID the POS makes for each export: pili-api echoes it, and names
    /// the one that made the first sync (`baseline_export_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export_id: Option<String>,
    pub exported_at: String,
    pub pos_sw_version: String,
    /// After the first sync every `PUT /catalog` is a request to publish the
    /// merged catalog to the platforms, unless it says `false` (default `true`).
    /// The POS always sends `false`: it asks for a publish only through
    /// `POST /catalog/publish` ([`crate::catalog_publish`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publish: Option<bool>,
    pub catalog: pos_catalog::Catalog,
}

/// A POS key waiting for a manual link in the dashboard (`pending_keys` of
/// the baseline answer and of `GET /catalog`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PendingKey {
    pub entity: String,
    pub key: String,
    /// `manual_link` so far.
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

/// The reason of a `held` change, and of a pending key.
pub const REASON_MANUAL_LINK: &str = "manual_link";

/// What a `PUT /catalog` was to pili-api (`mode` of the answer).
pub const MODE_BASELINE: &str = "baseline";
/// The first sync is done: the export is only stored, never merged.
pub const MODE_STORED: &str = "stored";

/// Answer of `PUT /catalog` (202).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogAccepted {
    /// The canonical content hash of the catalog pili-api computed (not the
    /// SHA-256 of the bytes sent).
    #[serde(default)]
    pub catalog_version: Option<String>,
    #[serde(default)]
    pub issues: Vec<CatalogIssue>,
    /// The request's `export_id`, echoed (absent when it had none).
    #[serde(default)]
    pub export_id: Option<String>,
    /// Hex SHA-256 of the bytes of the `catalog` member as pili-api got them.
    #[serde(default)]
    pub catalog_sha256: Option<String>,
    /// With `mode` `baseline`: the head of the feed BEFORE the first sync's
    /// own changes (the feed replays them). With `stored`: the head now,
    /// which the POS never takes as its cursor (the pull owns it).
    #[serde(default)]
    pub changes_version: Option<i64>,
    /// `baseline` (this export made the first sync) or `stored` (the first
    /// sync was done before: nothing of it reaches the merged catalog).
    /// Absent from a v1 server.
    #[serde(default)]
    pub mode: Option<String>,
    /// The `export_id` of the export that made the first sync (null when
    /// that export had none).
    #[serde(default)]
    pub baseline_export_id: Option<String>,
    /// The first sync's counts (`mode` `baseline` only): entities matched
    /// with the dashboard's, created from the export, given a `d-` key, and
    /// waiting for a manual link in the dashboard.
    #[serde(default)]
    pub linked: Option<u64>,
    #[serde(default)]
    pub created: Option<u64>,
    #[serde(default)]
    pub assigned: Option<u64>,
    #[serde(default)]
    pub pending: Option<u64>,
    /// The POS keys counted in `pending` (`mode` `baseline` only; absent
    /// from an older server).
    #[serde(default)]
    pub pending_keys: Option<Vec<PendingKey>>,
}

/// Answer of `GET /catalog`: the merged catalog in one snapshot. The
/// catalog stays raw JSON here (its entities carry `sort_order`, `active`
/// and their parent's key beside the neutral shape; retired ones are
/// listed with `active: false`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CatalogSnapshot {
    #[serde(default)]
    pub catalog_version: Option<String>,
    /// The head of the feed the snapshot reflects: the POS continues with
    /// `GET /catalog/changes?after=<changes_version>`.
    #[serde(default)]
    pub changes_version: Option<i64>,
    /// The `export_id` of the export that made the first sync.
    #[serde(default)]
    pub baseline_export_id: Option<String>,
    #[serde(default)]
    pub catalog: serde_json::Value,
    /// The effective `changed_at` of every field that has one, keyed
    /// `<entity>:<key>:<field>`. Absent from an older server: the
    /// snapshot's fields then have no instant.
    #[serde(default)]
    pub clocks: std::collections::BTreeMap<String, String>,
    /// The POS keys that wait for a manual link in the dashboard (absent
    /// from an older server).
    #[serde(default)]
    pub pending_keys: Option<Vec<PendingKey>>,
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
    /// `applied`, `superseded`, `held` or `invalid`.
    pub outcome: String,
    #[serde(default)]
    pub message: Option<String>,
    /// `held` only: why (`manual_link`: the key, or the parent key of a
    /// `_create`, waits for a manual link in the dashboard). Nothing is
    /// stored on pili-api: the same change is sent again later.
    #[serde(default)]
    pub reason: Option<String>,
    /// `applied` only: the effective `changed_at` (pili-api clamps one more
    /// than 2 minutes ahead of its receive time). The POS keeps it as the
    /// field's clock.
    #[serde(default)]
    pub changed_at: Option<String>,
    /// `superseded`: the `change_id` of the winning change (absent for a
    /// `_create` of an entity the first sync linked and nothing touched
    /// since).
    #[serde(default)]
    pub superseded_by: Option<String>,
    /// On every `superseded` result, and on an `invalid` one when the
    /// entity and the field exist: the value pili-api holds and the instant
    /// of its last change. For a `_create`, the entity as it is (the
    /// `_create` shape, without its children).
    #[serde(default)]
    pub current: Option<CurrentValue>,
}

/// The value of a field on pili-api ([`CatalogChangeResult::current`]).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CurrentValue {
    #[serde(default)]
    pub value: serde_json::Value,
    /// Absent when the field has no clock (a name in a language the entity
    /// does not have: `value` is then `""`).
    #[serde(default)]
    pub changed_at: Option<String>,
    /// For a `_create`: the clock of each field of the entity
    /// (`{"price_cents": "...", "names.fr": "..."}`, the fields without a
    /// clock left out); `changed_at` is then the newest of them.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub clocks: std::collections::BTreeMap<String, String>,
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
    /// `after` is beyond the head of the feed (pili-api's database was
    /// restored): the POS merges `GET /catalog` again and continues from
    /// its `changes_version`.
    #[serde(default)]
    pub reset: bool,
}

/// Body of `POST /catalog/publish`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PublishRequest {
    pub request_id: String,
}

/// Answer of `POST /catalog/publish` (202): where the publish of the merged
/// catalog to the platforms stands. The same `request_id` again answers the same
/// publish, as it stands now.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PublishAnswer {
    #[serde(default)]
    pub publish_id: Option<String>,
    #[serde(default)]
    pub request_id: Option<String>,
    /// `queued`, `held`, `published` or `failed`.
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub changes_version: Option<i64>,
    #[serde(default)]
    pub requested_at: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
}

/// One entry of `GET /inventory`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct InventoryState {
    pub key: String,
    /// The effective state now (a sold-out whose `until` passed reads
    /// `true`).
    pub available: bool,
    #[serde(default)]
    pub until: Option<String>,
    /// Who wrote the state last: `pos` or `dashboard`.
    #[serde(default)]
    pub origin: String,
    /// When pili-api received that write.
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// Answer of `GET /inventory`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct InventoryAnswer {
    #[serde(default)]
    pub items: Vec<InventoryState>,
    #[serde(default)]
    pub options: Vec<InventoryState>,
    #[serde(default)]
    pub server_time: Option<String>,
}
