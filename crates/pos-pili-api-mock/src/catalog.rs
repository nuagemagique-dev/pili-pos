//! The two-way catalog sync on the mock's side, after pili-api's own
//! catalog sync contract (`/mnt/project-files/pili-api/catalog-sync-contract.md`; the POS's
//! reading: section 5 of `docs/internal/design/EXTERNAL_ORDERS_API.md`):
//! `GET /catalog`, `PUT /catalog`, `POST /catalog/changes` and
//! `GET /catalog/changes`.
//!
//! - The first `PUT /catalog` makes the first sync (`mode` `baseline`): its
//!   answer gives the head of the feed BEFORE the first sync's own changes,
//!   which the feed then holds (a `_create` per entity it created, origin
//!   `pos`, parents first and without children; with a dashboard menu held
//!   before ([`Inner::dashboard_menu`]): the dashboard's presentation of a
//!   linked entity as changes of origin `dashboard`, the dashboard-only
//!   entities as `_create`s of `d-` keys). Every later `PUT` is only stored
//!   (`mode` `stored`). Both echo `export_id` and answer `catalog_sha256`,
//!   the SHA-256 of the `catalog` member's bytes as received.
//! - Last write wins per field by `changed_at`; on a tie the dashboard
//!   wins, between two changes of one origin the greater `change_id`. A
//!   `changed_at` more than 2 minutes ahead of the receive time is that
//!   time (the effective one); times are truncated to microseconds. An
//!   edit made in the dashboard is stamped now, or 1 µs after the field's
//!   clock when that clock is ahead.
//! - `applied` gives the effective `changed_at`; `superseded` names the
//!   winner (`superseded_by`) and carries `current` `{value, changed_at}`,
//!   and so does an `invalid` result of a field that exists. A `_create`
//!   of an existing key is `superseded` with the entity as `current`. A
//!   `_create` with nested children, an unknown key or an unknown parent
//!   is `invalid`. A replay answers the stored result; the same
//!   `change_id` with other content is `invalid`.
//! - More than 200 changes: 413 `too_many_changes`; no changes, a change
//!   without `change_id` or `changed_at`, a NUL character: 400
//!   `invalid_request`.
//! - The feed holds every applied change, the POS's own included, with the
//!   effective `changed_at` and `origin_changed_at`. A cursor beyond the
//!   head answers `reset: true`.
//! - `GET /catalog` answers 404 `no_catalog` before the first sync, then
//!   the merged catalog with `sort_order` and `active` on every entity,
//!   the parent keys, `baseline_export_id` and `clocks` keyed
//!   `entity:key:field`.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, FixedOffset, SecondsFormat, Timelike};
use serde_json::{Value, json};

use crate::{Inner, has_nul, rfc3339};

/// The most changes of one `POST /catalog/changes`.
pub const MAX_CHANGES: usize = 200;
/// The largest feed page.
pub const MAX_PAGE: usize = 500;
/// How far in the future a `changed_at` may be before it is clamped.
const FUTURE_TOLERANCE_SECS: i64 = 120;

const ENTITIES: [&str; 4] = ["category", "item", "group", "option"];
const VAT: [&str; 5] = ["A", "B", "C", "D", "X"];
const ALLERGENS: [&str; 14] = [
    "gluten",
    "crustaceans",
    "eggs",
    "fish",
    "peanuts",
    "soybeans",
    "milk",
    "nuts",
    "celery",
    "mustard",
    "sesame",
    "sulphites",
    "lupin",
    "molluscs",
];

/// The last change that set a field.
#[derive(Debug, Clone)]
pub struct Clock {
    pub changed_at: DateTime<FixedOffset>,
    pub origin: String,
    pub change_id: String,
    /// The value that change set.
    pub value: Value,
}

/// The catalog side of the mock's state.
#[derive(Debug, Default)]
pub struct CatalogSync {
    /// The merged catalog (`None`: the first sync is not done), in the
    /// neutral nested shape with `sort_order` and `active` on every entity.
    pub current: Option<Value>,
    /// A menu made in the dashboard before the first sync: the baseline
    /// matches the export with it.
    pub dashboard_menu: Option<Value>,
    /// The `export_id` of the export that made the first sync.
    pub baseline_export_id: Option<String>,
    /// The last `version` given.
    pub head: i64,
    /// The applied changes, in version order.
    pub feed: Vec<Value>,
    /// Every change received by `POST /catalog/changes`, repeats included.
    pub received: Vec<Value>,
    /// The changes that lost to a later one of the same field.
    pub losing: Vec<Value>,
    pub clocks: BTreeMap<(String, String, String), Clock>,
    /// The stored result of each `change_id`, with the content it judged.
    pub results: BTreeMap<String, (Value, Value)>,
    /// The (entity, key) pili-api knows.
    pub known: BTreeSet<(String, String)>,
    /// The last number given to a dashboard change without a `change_id`.
    pub dashboard_seq: u64,
}

/// A time as pili-api writes it: UTC, truncated to microseconds.
pub fn stamp(at: DateTime<FixedOffset>) -> String {
    truncate(at)
        .with_timezone(&chrono::Utc)
        .to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

fn truncate(at: DateTime<FixedOffset>) -> DateTime<FixedOffset> {
    let micros = at.nanosecond() / 1_000 * 1_000;
    at.with_nanosecond(micros).unwrap_or(at)
}

fn now() -> DateTime<FixedOffset> {
    truncate(chrono::Utc::now().fixed_offset())
}

/// The content id of a catalog (canonical, not the bytes sent): the hash of
/// its neutral shape, or a counter for a body that is not one.
fn content_version(catalog: &Value, n: usize) -> String {
    serde_json::from_value::<pos_catalog::Catalog>(catalog.clone())
        .map_or_else(|_| format!("v{n}"), |c| pos_catalog::hash(&c))
}

/// Hex SHA-256 of the `catalog` member of a raw `PUT /catalog` body, as
/// its bytes came (`None` when the body is not an object holding one).
pub fn catalog_sha256(raw: &[u8]) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    #[derive(serde::Deserialize)]
    struct Body<'a> {
        #[serde(borrow)]
        catalog: &'a serde_json::value::RawValue,
    }
    let body: Body<'_> = serde_json::from_slice(raw).ok()?;
    Some(
        Sha256::digest(body.catalog.get().as_bytes())
            .iter()
            .fold(String::new(), |mut hex, b| {
                let _ = write!(hex, "{b:02x}");
                hex
            }),
    )
}

/// The parent of an entity as (entity, member of a `_create` value).
fn parent_of(entity: &str) -> Option<(&'static str, &'static str)> {
    match entity {
        "item" => Some(("category", "category_key")),
        "group" => Some(("item", "item_key")),
        "option" => Some(("group", "group_key")),
        _ => None,
    }
}

/// The synced fields of one entity (a `_create` value, or an entity of the
/// catalog), the members it leaves out taking the POS defaults.
fn fields_of(entity: &str, obj: &Value) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for (lang, name) in obj["names"].as_object().into_iter().flatten() {
        out.push((format!("names.{lang}"), name.clone()));
    }
    let or = |member: &str, default: Value| match &obj[member] {
        Value::Null => default,
        v => v.clone(),
    };
    out.push(("sort_order".into(), or("sort_order", json!(0))));
    out.push(("active".into(), or("active", json!(true))));
    match entity {
        "item" => {
            for member in ["price_cents", "vat_eat_in", "vat_takeaway", "category_key"] {
                out.push((member.into(), obj[member].clone()));
            }
            out.push(("code".into(), obj["code"].clone()));
            out.push(("on_pos".into(), or("on_pos", json!(true))));
            out.push(("kitchen".into(), or("kitchen", json!(true))));
            out.push(("open_price".into(), or("open_price", json!(false))));
            out.push(("sold_by_weight".into(), or("sold_by_weight", json!(false))));
            out.push(("allergens".into(), obj["allergens"].clone()));
        }
        "group" => {
            out.push(("min".into(), or("min", json!(0))));
            out.push(("max".into(), obj["max"].clone()));
        }
        "option" => {
            out.push(("price_cents".into(), or("price_cents", json!(0))));
            out.push(("allergens".into(), obj["allergens"].clone()));
        }
        _ => {}
    }
    out
}

/// The `_create` shape of an entity of the merged catalog: without its
/// children, with its parent's key and `available: true`.
fn create_shape(entity: &str, obj: &Value, parent: Option<&str>) -> Value {
    let mut out = obj.clone();
    match entity {
        "item" => {
            out["groups"] = json!([]);
            out["available"] = json!(true);
        }
        "group" => {
            out["options"] = json!([]);
            if let Some(p) = parent {
                out["item_key"] = json!(p);
            }
        }
        "option" => {
            out["available"] = json!(true);
            if let Some(p) = parent {
                out["group_key"] = json!(p);
            }
        }
        _ => {}
    }
    out
}

fn text_ok(value: &Value, max: usize) -> bool {
    value
        .as_str()
        .is_some_and(|s| s.trim().chars().count() <= max)
}

fn int_in(value: &Value, min: i64, max: i64) -> bool {
    value.as_i64().is_some_and(|v| (min..=max).contains(&v))
}

fn allergens_ok(value: &Value) -> bool {
    if value.is_null() {
        return true;
    }
    let Some(obj) = value.as_object() else {
        return false;
    };
    obj.keys().all(|k| k == "contains" || k == "may_contain")
        && ["contains", "may_contain"].iter().all(|level| {
            obj.get(*level).is_none_or(|list| {
                list.as_array().is_some_and(|codes| {
                    codes
                        .iter()
                        .all(|c| c.as_str().is_some_and(|c| ALLERGENS.contains(&c)))
                })
            })
        })
}

/// The check of one field's value; `Err` is the `invalid` message.
fn check_value(entity: &str, field: &str, value: &Value) -> Result<(), String> {
    let ok = match (entity, field) {
        ("category" | "item" | "group" | "option", "names.fr") => {
            if value.is_null() || value.as_str().is_some_and(|s| s.trim().is_empty()) {
                return Err("names.fr cannot be removed".into());
            }
            text_ok(value, 200)
        }
        (_, f) if f.starts_with("names.") && f.len() > "names.".len() => {
            value.is_null() || text_ok(value, 200)
        }
        (_, "sort_order") => int_in(value, -1_000_000, 1_000_000),
        (_, "active") | ("item", "on_pos" | "kitchen" | "open_price" | "sold_by_weight") => {
            value.is_boolean()
        }
        ("item" | "option", "price_cents") => int_in(value, 0, 10_000_000),
        ("item" | "option", "allergens") => allergens_ok(value),
        ("item", "vat_eat_in" | "vat_takeaway") => {
            if !value.as_str().is_some_and(|v| VAT.contains(&v)) {
                return Err(format!(
                    "{field} must be one of the VAT letters A, B, C, D, X"
                ));
            }
            true
        }
        ("item", "category_key") => value.as_str().is_some_and(|v| !v.is_empty()),
        ("item", "code") => value.is_null() || text_ok(value, 40),
        ("group", "min") => int_in(value, 0, 99),
        ("group", "max") => value.is_null() || int_in(value, 1, 99),
        _ => return Err(format!("unknown field {field:?} of {entity}")),
    };
    if ok {
        Ok(())
    } else {
        Err(format!("value of {entity} {field}: {value}"))
    }
}

/// The checks of a change that do not need the catalog.
fn check(change: &Value) -> Result<(), String> {
    if change["origin"] != "pos" && change["origin"] != "dashboard" {
        return Err(format!("origin {} is not pos", change["origin"]));
    }
    let entity = change["entity"].as_str().unwrap_or_default();
    if !ENTITIES.contains(&entity) {
        return Err(format!("unknown entity {}", change["entity"]));
    }
    if change["key"].as_str().is_none_or(str::is_empty) {
        return Err("a key expected".into());
    }
    if change["author"]
        .as_str()
        .is_some_and(|a| a.chars().count() > 100)
    {
        return Err("author is longer than 100 characters".into());
    }
    if rfc3339(&change["changed_at"]).is_none() {
        return Err(format!(
            "changed_at is not RFC 3339: {}",
            change["changed_at"]
        ));
    }
    let field = change["field"].as_str().unwrap_or_default();
    let value = &change["value"];
    if field != "_create" {
        return check_value(entity, field, value);
    }
    if !value.is_object() || value["key"] != change["key"] {
        return Err("the _create value must be the entity, under its key".into());
    }
    if entity == "item" && value["groups"].as_array().is_some_and(|g| !g.is_empty()) {
        return Err(
            "an item is created without its groups: send each group as its own _create".into(),
        );
    }
    if entity == "group" && value["options"].as_array().is_some_and(|o| !o.is_empty()) {
        return Err(
            "a group is created without its options: send each option as its own _create".into(),
        );
    }
    if value["names"]["fr"]
        .as_str()
        .is_none_or(|n| n.trim().is_empty())
    {
        return Err("a _create needs a French name".into());
    }
    if entity == "item" {
        for member in ["price_cents", "vat_eat_in", "vat_takeaway"] {
            if value[member].is_null() {
                return Err(format!("a _create of an item needs {member}"));
            }
        }
    }
    for (f, v) in fields_of(entity, value) {
        check_value(entity, &f, &v)?;
    }
    if entity == "group" {
        let (min, max) = (value["min"].as_i64().unwrap_or(0), value["max"].as_i64());
        if max.is_some_and(|max| min > max) {
            return Err("min is above max".into());
        }
    }
    Ok(())
}

/// What a replay compares: everything but the author.
fn content(change: &Value) -> Value {
    json!({
        "origin": change["origin"], "entity": change["entity"], "key": change["key"],
        "field": change["field"], "value": change["value"],
        "changed_at": rfc3339(&change["changed_at"]).map(stamp),
    })
}

impl Inner {
    fn knows(&self, entity: &str, key: &str) -> bool {
        self.catalog
            .known
            .contains(&(entity.to_string(), key.to_string()))
    }

    /// One change through the checks and the conflict rule; returns its
    /// result (`origin` already filled in).
    pub fn submit_change(&mut self, change: &Value) -> Value {
        let change_id = change["change_id"].as_str().unwrap_or_default().to_string();
        if let Some((judged, done)) = self.catalog.results.get(&change_id) {
            if *judged == content(change) {
                return done.clone();
            }
            return json!({ "change_id": change_id, "version": null, "outcome": "invalid",
                           "message": "change_id already used for another change" });
        }
        let invalid = |message: String| {
            json!({ "change_id": change_id, "version": null, "outcome": "invalid",
                    "message": message })
        };
        let entity = change["entity"].as_str().unwrap_or_default();
        let key = change["key"].as_str().unwrap_or_default();
        let field = change["field"].as_str().unwrap_or_default();
        let known = self.knows(entity, key);
        let result = if field != "_create" && ENTITIES.contains(&entity) && !known {
            // Not kept: the entity is unknown.
            return invalid(format!("unknown {entity} {key:?}"));
        } else if let Err(message) = check(change) {
            let mut result = invalid(message);
            if known && let Some(current) = self.current_of(entity, key, field) {
                result["current"] = current;
            }
            result
        } else if field == "_create" && known {
            self.superseded_create(&change_id, entity, key)
        } else if let Some(missing) = self.missing_parent(change) {
            invalid(missing)
        } else if entity == "item"
            && field == "category_key"
            && !self.knows("category", change["value"].as_str().unwrap_or_default())
        {
            invalid(format!("unknown category {}", change["value"]))
        } else {
            self.apply_change(&change_id, change)
        };
        self.catalog
            .results
            .insert(change_id, (content(change), result.clone()));
        result
    }

    /// `current` of a field: its value on pili-api and the effective instant
    /// of its last change (absent when it has none: a name in a language the
    /// entity does not have, `""`).
    fn current_of(&self, entity: &str, key: &str, field: &str) -> Option<Value> {
        if field == "_create" {
            return None;
        }
        let id = (entity.to_string(), key.to_string(), field.to_string());
        match self.catalog.clocks.get(&id) {
            Some(clock) => {
                Some(json!({ "value": clock.value, "changed_at": stamp(clock.changed_at) }))
            }
            None if field.starts_with("names.") => Some(json!({ "value": "" })),
            None => None,
        }
    }

    /// A `_create` of a key pili-api has: `superseded`, the entity as it is
    /// in `current`.
    fn superseded_create(&self, change_id: &str, entity: &str, key: &str) -> Value {
        let (obj, parent) = self
            .catalog
            .current
            .as_ref()
            .and_then(|c| locate(c, entity, key))
            .unwrap_or((json!({ "key": key }), None));
        let own = (entity.to_string(), key.to_string(), "_create".to_string());
        let winner = self.catalog.clocks.get(&own).cloned().or_else(|| {
            self.catalog
                .clocks
                .iter()
                .filter(|((e, k, _), _)| e == entity && k == key)
                .map(|(_, c)| c.clone())
                .max_by_key(|c| c.changed_at)
        });
        let mut result = json!({
            "change_id": change_id, "version": null, "outcome": "superseded",
            "current": { "value": create_shape(entity, &obj, parent.as_deref()) },
        });
        if let Some(winner) = winner {
            result["superseded_by"] = json!(winner.change_id);
            result["current"]["changed_at"] = json!(stamp(winner.changed_at));
        }
        result
    }

    fn missing_parent(&self, change: &Value) -> Option<String> {
        if change["field"] != "_create" {
            return None;
        }
        let entity = change["entity"].as_str().unwrap_or_default();
        let (parent, member) = parent_of(entity)?;
        match change["value"][member].as_str() {
            Some(k) if self.knows(parent, k) => None,
            other => Some(format!("unknown parent {parent} {other:?}")),
        }
    }

    fn wins(
        &self,
        id: &(String, String, String),
        at: DateTime<FixedOffset>,
        origin: &str,
        change_id: &str,
    ) -> bool {
        self.catalog.clocks.get(id).is_none_or(|old| {
            at > old.changed_at
                || (at == old.changed_at
                    && if origin == old.origin {
                        change_id >= old.change_id.as_str()
                    } else {
                        origin == "dashboard"
                    })
        })
    }

    fn apply_change(&mut self, change_id: &str, change: &Value) -> Value {
        let received = now();
        let mut changed_at = truncate(rfc3339(&change["changed_at"]).unwrap_or(received));
        if changed_at > received + chrono::Duration::seconds(FUTURE_TOLERANCE_SECS) {
            changed_at = received;
        }
        let origin = change["origin"].as_str().unwrap_or("pos").to_string();
        let entity = change["entity"].as_str().unwrap_or_default().to_string();
        let key = change["key"].as_str().unwrap_or_default().to_string();
        let field = change["field"].as_str().unwrap_or_default().to_string();
        let field_id = (entity.clone(), key.clone(), field.clone());
        if field != "_create" && !self.wins(&field_id, changed_at, &origin, change_id) {
            self.catalog.losing.push(change.clone());
            let winner = self
                .catalog
                .clocks
                .get(&field_id)
                .map(|c| c.change_id.clone());
            let mut result = json!({ "change_id": change_id, "version": null,
                                     "outcome": "superseded", "superseded_by": winner });
            if let Some(current) = self.current_of(&entity, &key, &field) {
                result["current"] = current;
            }
            return result;
        }
        let version = self.record(change_id, change, changed_at);
        json!({ "change_id": change_id, "version": version, "outcome": "applied",
                "changed_at": stamp(changed_at) })
    }

    /// Put an applied change in the feed, its clocks and the catalog.
    fn record(
        &mut self,
        change_id: &str,
        change: &Value,
        changed_at: DateTime<FixedOffset>,
    ) -> i64 {
        let origin = change["origin"].as_str().unwrap_or("pos").to_string();
        let entity = change["entity"].as_str().unwrap_or_default().to_string();
        let key = change["key"].as_str().unwrap_or_default().to_string();
        let field = change["field"].as_str().unwrap_or_default().to_string();
        self.catalog.head += 1;
        let version = self.catalog.head;
        let clock = Clock {
            changed_at,
            origin,
            change_id: change_id.to_string(),
            value: change["value"].clone(),
        };
        if field == "_create" {
            // Every field of the entity starts at its instant.
            for (f, value) in fields_of(&entity, &change["value"]) {
                self.catalog.clocks.insert(
                    (entity.clone(), key.clone(), f),
                    Clock {
                        value,
                        ..clock.clone()
                    },
                );
            }
            self.catalog.known.insert((entity.clone(), key.clone()));
        }
        self.catalog.clocks.insert((entity, key, field), clock);
        let mut stored = change.clone();
        stored["change_id"] = json!(change_id);
        stored["version"] = json!(version);
        stored["origin_changed_at"] = change["changed_at"].clone();
        stored["changed_at"] = json!(stamp(changed_at));
        self.catalog.feed.push(stored);
        if let Some(catalog) = self.catalog.current.as_mut() {
            materialize(catalog, change);
        }
        version
    }

    /// Put `change` into the feed as it is, without the checks or the
    /// conflict rule (a faulty or hostile feed: a value pili-api should
    /// have refused, an unknown entity). Gets the next `version`;
    /// `changed_at` (now) and `change_id` are filled in when missing.
    /// Returns its version.
    pub fn push_raw_feed(&mut self, mut change: Value) -> i64 {
        self.catalog.head += 1;
        let version = self.catalog.head;
        if change.get("change_id").is_none_or(Value::is_null) {
            self.catalog.dashboard_seq += 1;
            change["change_id"] = json!(format!("d-raw-{}", self.catalog.dashboard_seq));
        }
        if change.get("changed_at").is_none_or(Value::is_null) {
            change["changed_at"] = json!(stamp(now()));
        }
        for (field, value) in [
            ("origin", json!("dashboard")),
            ("author", json!("Dashboard")),
        ] {
            if change.get(field).is_none_or(Value::is_null) {
                change[field] = value;
            }
        }
        change["version"] = json!(version);
        self.catalog.feed.push(change);
        version
    }

    /// An edit made in the dashboard: stamped now, or 1 µs after the field's
    /// clock when that clock is ahead, unless the change names its own
    /// `changed_at` (a test that sets the instant).
    pub fn dashboard_edit(&mut self, mut change: Value) -> Value {
        self.catalog.dashboard_seq += 1;
        let n = self.catalog.dashboard_seq;
        if change.get("change_id").is_none_or(Value::is_null) {
            change["change_id"] = json!(format!("d-change-{n}"));
        }
        if change.get("author").is_none_or(Value::is_null) {
            change["author"] = json!("Dashboard");
        }
        change["origin"] = json!("dashboard");
        if change.get("changed_at").is_none_or(Value::is_null) {
            let id = (
                change["entity"].as_str().unwrap_or_default().to_string(),
                change["key"].as_str().unwrap_or_default().to_string(),
                change["field"].as_str().unwrap_or_default().to_string(),
            );
            let mut at = now();
            if let Some(clock) = self.catalog.clocks.get(&id)
                && clock.changed_at >= at
            {
                at = clock.changed_at + chrono::Duration::microseconds(1);
            }
            change["changed_at"] = json!(stamp(at));
        }
        self.submit_change(&change)
    }

    /// `POST /catalog/changes`.
    pub(crate) fn post_changes(&mut self, body: &Value) -> Result<Value, (u16, String)> {
        let Some(changes) = body["changes"].as_array() else {
            return Err((400, "changes expected".into()));
        };
        if changes.len() > MAX_CHANGES {
            return Err((413, format!("at most {MAX_CHANGES} changes")));
        }
        if changes.is_empty() {
            return Err((400, "a batch without changes".into()));
        }
        if has_nul(body) {
            return Err((400, "a NUL character".into()));
        }
        if changes.iter().any(|c| {
            c["change_id"].as_str().is_none_or(str::is_empty) || !c["changed_at"].is_string()
        }) {
            return Err((400, "a change without a change_id or a changed_at".into()));
        }
        let mut results = Vec::with_capacity(changes.len());
        for change in changes {
            self.catalog.received.push(change.clone());
            let mut change = change.clone();
            if change.get("origin").is_none_or(Value::is_null) {
                change["origin"] = json!("pos");
            }
            if change["origin"] != "pos" {
                let id = change["change_id"].clone();
                results.push(json!({ "change_id": id, "version": null, "outcome": "invalid",
                                     "message": format!("origin {} is not pos", change["origin"]) }));
                continue;
            }
            results.push(self.submit_change(&change));
        }
        Ok(json!({ "results": results }))
    }

    /// `GET /catalog/changes?after=<version>&limit=<n>`.
    pub(crate) fn list_changes(&self, after: i64, limit: usize) -> Value {
        if after > self.catalog.head {
            return json!({ "changes": [], "next": self.catalog.head, "more": false,
                           "reset": true });
        }
        let limit = limit.clamp(1, MAX_PAGE);
        let newer: Vec<&Value> = self
            .catalog
            .feed
            .iter()
            .filter(|c| c["version"].as_i64().unwrap_or(0) > after)
            .collect();
        let more = newer.len() > limit;
        let page: Vec<Value> = newer.into_iter().take(limit).cloned().collect();
        let next = page
            .last()
            .and_then(|c| c["version"].as_i64())
            .unwrap_or(after.max(0));
        json!({ "changes": page, "next": next, "more": more })
    }

    /// `GET /catalog`: `None` before the first sync.
    pub(crate) fn get_catalog(&self) -> Option<Value> {
        let catalog = self.catalog.current.as_ref()?;
        let clocks: serde_json::Map<String, Value> = self
            .catalog
            .clocks
            .iter()
            .filter(|((_, _, field), _)| field != "_create")
            .map(|((entity, key, field), clock)| {
                (
                    format!("{entity}:{key}:{field}"),
                    json!(stamp(clock.changed_at)),
                )
            })
            .collect();
        Some(json!({
            "catalog_version": content_version(catalog, self.catalogs.len()),
            "changes_version": self.catalog.head,
            "baseline_export_id": self.catalog.baseline_export_id,
            "catalog": served(catalog),
            "clocks": clocks,
        }))
    }

    /// `PUT /catalog` (its body already logged in `catalogs`), with the
    /// SHA-256 of its `catalog` member's bytes. Public so a test can store
    /// a catalog whose answer it then loses.
    pub fn put_catalog(&mut self, body: &Value, catalog_sha256: &str) -> Value {
        let catalog = body["catalog"].clone();
        let export_id = body["export_id"].as_str().map(str::to_string);
        let issues = std::mem::take(&mut self.catalog_issues);
        if self.catalog.current.is_some() {
            // The first sync is done: stored, never merged.
            let mut answer = json!({
                "catalog_version": content_version(&catalog, self.catalogs.len()),
                "catalog_sha256": catalog_sha256, "issues": issues,
                "changes_version": self.catalog.head, "mode": "stored",
                "baseline_export_id": self.catalog.baseline_export_id,
            });
            if let Some(id) = export_id {
                answer["export_id"] = json!(id);
            }
            return answer;
        }
        let before = self.catalog.head;
        let counts = self.first_sync(&catalog);
        self.catalog.baseline_export_id.clone_from(&export_id);
        let merged = self.catalog.current.clone().unwrap_or_default();
        let mut answer = json!({
            "catalog_version": content_version(&merged, self.catalogs.len()),
            "catalog_sha256": catalog_sha256, "issues": issues,
            "changes_version": before, "mode": "baseline",
            "baseline_export_id": export_id,
            "linked": counts.0, "created": counts.1, "assigned": counts.2, "pending": 0,
        });
        if let Some(id) = export_id {
            answer["export_id"] = json!(id);
        }
        answer
    }

    /// The first sync: the export matched with the dashboard menu, each
    /// step a change of the feed. Returns (linked, created, assigned).
    fn first_sync(&mut self, export: &Value) -> (u64, u64, u64) {
        let dashboard = self
            .catalog
            .dashboard_menu
            .take()
            .unwrap_or_else(|| json!({}));
        self.catalog.current = Some(json!({ "categories": [], "items": [] }));
        let mut sync = FirstSync::new(now());
        sync.categories(export, &dashboard);
        sync.items(export, &dashboard);
        sync.dashboard_only(&dashboard);
        for change in std::mem::take(&mut sync.feed) {
            let id = change["change_id"].as_str().unwrap_or_default().to_string();
            self.record(&id, &change, sync.at);
        }
        (sync.linked, sync.created, sync.assigned)
    }

    /// The first sync was done before (by another POS database): pili-api
    /// holds `catalog`, every field last changed at `at` (`None`: no clocks).
    pub fn hold_catalog(&mut self, catalog: Value, at: Option<DateTime<FixedOffset>>) {
        self.catalog.known.extend(entities(&catalog).into_keys());
        if let Some(at) = at {
            for ((entity, key), obj) in entities(&catalog) {
                for (field, value) in fields_of(&entity, &obj) {
                    self.catalog.clocks.insert(
                        (entity.clone(), key.clone(), field),
                        Clock {
                            changed_at: truncate(at),
                            origin: "dashboard".into(),
                            change_id: "held".into(),
                            value,
                        },
                    );
                }
            }
        }
        if self.catalog.baseline_export_id.is_none() {
            self.catalog.baseline_export_id = Some("held-by-another-pos".into());
        }
        self.catalog.current = Some(catalog);
    }
}

/// The merged catalog as `GET /catalog` serves it: `sort_order` and
/// `active` on every entity, the parent's key on groups and options, no
/// `code` when there is none, no `sold_by_weight` when it is false, and
/// `available` = `active`.
fn served(catalog: &Value) -> Value {
    let mut out = catalog.clone();
    let fill = |v: &mut Value| {
        if v["sort_order"].is_null() {
            v["sort_order"] = json!(0);
        }
        if v["active"].is_null() {
            v["active"] = json!(true);
        }
    };
    for category in out["categories"].as_array_mut().into_iter().flatten() {
        fill(category);
    }
    for item in out["items"].as_array_mut().into_iter().flatten() {
        fill(item);
        let key = item["key"].clone();
        item["available"] = item["active"].clone();
        if let Some(obj) = item.as_object_mut() {
            if obj.get("code").is_some_and(Value::is_null) {
                obj.remove("code");
            }
            if obj.get("sold_by_weight") == Some(&json!(false)) {
                obj.remove("sold_by_weight");
            }
        }
        for group in item["groups"].as_array_mut().into_iter().flatten() {
            fill(group);
            group["item_key"] = key.clone();
            let gkey = group["key"].clone();
            for option in group["options"].as_array_mut().into_iter().flatten() {
                fill(option);
                option["group_key"] = gkey.clone();
                option["available"] = option["active"].clone();
            }
        }
    }
    out
}

/// An entity of the catalog and its parent's key.
fn locate(catalog: &Value, entity: &str, key: &str) -> Option<(Value, Option<String>)> {
    entities(catalog)
        .remove(&(entity.to_string(), key.to_string()))
        .map(|obj| {
            let parent = match entity {
                "group" => obj["item_key"].as_str().map(str::to_string),
                "option" => obj["group_key"].as_str().map(str::to_string),
                _ => None,
            };
            (obj, parent)
        })
}

/// The `/mock/catalog...` control routes (`segments` after `/mock/`);
/// `None` when the route is not one of them.
pub(crate) fn control(
    mock: &crate::PiliApiMock,
    method: &str,
    segments: &[&str],
    body: Value,
) -> Option<(u16, Value)> {
    let list = |body: &Value| match (&body["change"], &body["changes"]) {
        (Value::Object(_), _) => Some(vec![body["change"].clone()]),
        (_, Value::Array(list)) => Some(list.clone()),
        _ => None,
    };
    let expected = || {
        Some((
            400,
            json!({ "error": "change or changes expected",
                    "message": "change or changes expected" }),
        ))
    };
    match (method, segments) {
        ("PUT", ["catalog"]) => {
            // The first sync was done before (by another POS database).
            let mut inner = mock.inner();
            inner.hold_catalog(body, None);
            Some((200, json!({ "changes_version": inner.catalog.head })))
        }
        ("PUT", ["dashboard-menu"]) => {
            // A menu made in the dashboard before the first sync.
            mock.inner().catalog.dashboard_menu = Some(body);
            Some((200, json!({})))
        }
        ("POST", ["catalog", "changes"]) => {
            let Some(changes) = list(&body) else {
                return expected();
            };
            let results: Vec<Value> = changes
                .into_iter()
                .map(|c| mock.dashboard_change(c))
                .collect();
            Some((200, json!({ "results": results })))
        }
        ("POST", ["catalog", "feed"]) => {
            // Raw feed entries, past every check (fault injection).
            let Some(changes) = list(&body) else {
                return expected();
            };
            let mut inner = mock.inner();
            let versions: Vec<i64> = changes
                .into_iter()
                .map(|c| inner.push_raw_feed(c))
                .collect();
            Some((200, json!({ "versions": versions })))
        }
        ("GET", ["catalog", "changes"]) => {
            let inner = mock.inner();
            Some((
                200,
                json!({
                    "head": inner.catalog.head,
                    "feed": inner.catalog.feed,
                    "received": inner.catalog.received,
                    "losing": inner.catalog.losing,
                }),
            ))
        }
        _ => None,
    }
}

/// Every entity of a catalog by (entity, key), with its parent's key.
pub(crate) fn entities(catalog: &Value) -> BTreeMap<(String, String), Value> {
    let mut out = BTreeMap::new();
    let key = |v: &Value| v["key"].as_str().unwrap_or_default().to_string();
    for category in catalog["categories"].as_array().into_iter().flatten() {
        out.insert(("category".into(), key(category)), category.clone());
    }
    for item in catalog["items"].as_array().into_iter().flatten() {
        out.insert(("item".into(), key(item)), item.clone());
        for group in item["groups"].as_array().into_iter().flatten() {
            let mut g = group.clone();
            g["item_key"] = json!(key(item));
            out.insert(("group".into(), key(group)), g);
            for option in group["options"].as_array().into_iter().flatten() {
                let mut o = option.clone();
                o["group_key"] = json!(key(group));
                out.insert(("option".into(), key(option)), o);
            }
        }
    }
    out
}

/// Apply an applied change to the stored catalog (best effort: a key the
/// catalog does not hold is left in the feed only).
fn materialize(catalog: &mut Value, change: &Value) {
    let entity = change["entity"].as_str().unwrap_or_default();
    let key = change["key"].as_str().unwrap_or_default();
    let field = change["field"].as_str().unwrap_or_default();
    let value = &change["value"];
    if field == "_create" {
        if find(catalog, entity, key).is_some() {
            return;
        }
        let mut whole = value.clone();
        if let Some(obj) = whole.as_object_mut() {
            obj.remove("item_key");
            obj.remove("group_key");
        }
        match entity {
            "item" if whole["groups"].is_null() => whole["groups"] = json!([]),
            "group" if whole["options"].is_null() => whole["options"] = json!([]),
            _ => {}
        }
        let list = match entity {
            "category" => catalog["categories"].as_array_mut(),
            "item" => catalog["items"].as_array_mut(),
            "group" => {
                let parent = value["item_key"].as_str().unwrap_or_default();
                find(catalog, "item", parent).and_then(|i| i["groups"].as_array_mut())
            }
            _ => {
                let parent = value["group_key"].as_str().unwrap_or_default();
                find(catalog, "group", parent).and_then(|g| g["options"].as_array_mut())
            }
        };
        if let Some(list) = list {
            list.push(whole);
        }
        return;
    }
    let Some(obj) = find(catalog, entity, key) else {
        return;
    };
    if let Some(lang) = field.strip_prefix("names.") {
        if !obj["names"].is_object() {
            obj["names"] = json!({});
        }
        if let Some(names) = obj["names"].as_object_mut() {
            if value.is_null() || value.as_str() == Some("") {
                names.remove(lang);
            } else {
                names.insert(lang.to_string(), value.clone());
            }
        }
    } else {
        obj[field] = value.clone();
    }
}

fn find<'a>(catalog: &'a mut Value, entity: &str, key: &str) -> Option<&'a mut Value> {
    let same = |v: &Value| v["key"].as_str() == Some(key);
    match entity {
        "category" => catalog["categories"]
            .as_array_mut()?
            .iter_mut()
            .find(|c| same(c)),
        "item" => catalog["items"]
            .as_array_mut()?
            .iter_mut()
            .find(|i| same(i)),
        "group" => catalog["items"]
            .as_array_mut()?
            .iter_mut()
            .filter_map(|i| i["groups"].as_array_mut())
            .flatten()
            .find(|g| same(g)),
        "option" => catalog["items"]
            .as_array_mut()?
            .iter_mut()
            .filter_map(|i| i["groups"].as_array_mut())
            .flatten()
            .filter_map(|g| g["options"].as_array_mut())
            .flatten()
            .find(|o| same(o)),
        _ => None,
    }
}

/// The feed changes of the first sync being built.
struct FirstSync {
    at: DateTime<FixedOffset>,
    feed: Vec<Value>,
    /// Dashboard keys matched with a POS entity.
    used: BTreeSet<String>,
    /// Dashboard category key to the key it has after the first sync.
    category_of: BTreeMap<String, String>,
    linked: u64,
    created: u64,
    assigned: u64,
}

/// The normalized French name of an entity.
fn french(v: &Value) -> String {
    v["names"]["fr"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_lowercase()
}

impl FirstSync {
    fn new(at: DateTime<FixedOffset>) -> Self {
        Self {
            at,
            feed: Vec::new(),
            used: BTreeSet::new(),
            category_of: BTreeMap::new(),
            linked: 0,
            created: 0,
            assigned: 0,
        }
    }

    fn push(&mut self, entity: &str, key: &str, field: &str, value: Value, origin: &str) {
        let mut change = json!({ "change_id": uuid::Uuid::new_v4().to_string(),
            "origin": origin, "author": "first sync", "entity": entity, "key": key,
            "field": field, "changed_at": stamp(self.at) });
        change["value"] = value;
        self.feed.push(change);
    }

    fn unused<'a>(&self, list: &'a Value, matches: impl Fn(&Value) -> bool) -> Option<&'a Value> {
        list.as_array()
            .into_iter()
            .flatten()
            .find(|d| matches(d) && !self.used.contains(d["key"].as_str().unwrap_or_default()))
    }

    /// Categories, matched by French name.
    fn categories(&mut self, export: &Value, dashboard: &Value) {
        for category in export["categories"].as_array().into_iter().flatten() {
            let key = category["key"].as_str().unwrap_or_default();
            let mut whole = category.clone();
            if whole["sort_order"].is_null() {
                whole["sort_order"] = json!(0);
            }
            whole["active"] = json!(true);
            let matched = self
                .unused(&dashboard["categories"], |d| french(d) == french(category))
                .cloned();
            self.push("category", key, "_create", whole.clone(), "pos");
            let Some(d) = matched else {
                self.created += 1;
                continue;
            };
            let old = d["key"].as_str().unwrap_or_default().to_string();
            self.used.insert(old.clone());
            self.category_of.insert(old, key.to_string());
            self.linked += 1;
            // The dashboard's presentation stays: the POS learns it.
            let mut kept = whole.clone();
            kept["names"] = d["names"].clone();
            if !d["sort_order"].is_null() && category["sort_order"].is_null() {
                kept["sort_order"] = d["sort_order"].clone();
            }
            let sent = fields_of("category", &whole);
            for (f, v) in fields_of("category", &kept) {
                if sent.iter().all(|(wf, wv)| *wf != f || *wv != v) {
                    self.push("category", key, &f, v, "dashboard");
                }
            }
        }
    }

    /// Items by French name and kind, then their groups and options.
    fn items(&mut self, export: &Value, dashboard: &Value) {
        for item in export["items"].as_array().into_iter().flatten() {
            let key = item["key"].as_str().unwrap_or_default();
            let mut whole = create_shape("item", item, None);
            whole["active"] = json!(true);
            if whole["sort_order"].is_null() {
                whole["sort_order"] = json!(0);
            }
            let kind = |v: &Value| v["kind"].as_str().unwrap_or("product").to_string();
            let matched = self
                .unused(&dashboard["items"], |d| {
                    french(d) == french(item) && kind(d) == kind(item)
                })
                .cloned();
            self.push("item", key, "_create", whole.clone(), "pos");
            if let Some(d) = matched {
                self.used
                    .insert(d["key"].as_str().unwrap_or_default().to_string());
                self.linked += 1;
                for (f, v) in d["names"].as_object().into_iter().flatten() {
                    if whole["names"][f] != *v {
                        self.push("item", key, &format!("names.{f}"), v.clone(), "dashboard");
                    }
                }
            } else {
                self.created += 1;
            }
            for group in item["groups"].as_array().into_iter().flatten() {
                let gkey = group["key"].as_str().unwrap_or_default();
                let mut g = create_shape("group", group, Some(key));
                g["active"] = json!(true);
                self.push("group", gkey, "_create", g, "pos");
                self.created += 1;
                for option in group["options"].as_array().into_iter().flatten() {
                    let okey = option["key"].as_str().unwrap_or_default();
                    let mut o = create_shape("option", option, Some(gkey));
                    o["active"] = json!(true);
                    self.push("option", okey, "_create", o, "pos");
                    self.created += 1;
                }
            }
        }
    }

    /// The dashboard-only entities get a `d-` key (products start off the POS).
    fn dashboard_only(&mut self, dashboard: &Value) {
        for d in dashboard["categories"].as_array().into_iter().flatten() {
            let old = d["key"].as_str().unwrap_or_default().to_string();
            if self.used.contains(&old) {
                continue;
            }
            let key = format!("d-{}", uuid::Uuid::new_v4());
            self.category_of.insert(old, key.clone());
            let mut whole = d.clone();
            whole["key"] = json!(key);
            self.push("category", &key, "_create", whole, "dashboard");
            self.assigned += 1;
        }
        for d in dashboard["items"].as_array().into_iter().flatten() {
            if self.used.contains(d["key"].as_str().unwrap_or_default()) {
                continue;
            }
            let key = format!("d-{}", uuid::Uuid::new_v4());
            let mut whole = create_shape("item", d, None);
            whole["key"] = json!(key);
            whole["on_pos"] = json!(false);
            if let Some(c) = d["category_key"]
                .as_str()
                .and_then(|c| self.category_of.get(c))
            {
                whole["category_key"] = json!(c);
            }
            self.push("item", &key, "_create", whole, "dashboard");
            self.assigned += 1;
        }
    }
}
