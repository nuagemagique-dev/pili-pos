//! The two-way catalog sync of contract v1.1 (section 5 of
//! `docs/internal/design/EXTERNAL_ORDERS_API.md`), on the mock's side:
//! `GET /catalog`, `PUT /catalog` with `changes_version`, `POST
//! /catalog/changes` and `GET /catalog/changes`.
//!
//! - Last write wins per field by `changed_at`, a tie goes to the
//!   dashboard; a `changed_at` more than 2 minutes in the future is
//!   clamped to the receive time (the feed carries the effective one and
//!   the original as `origin_changed_at`).
//! - Every applied change gets the next `version` of the location's
//!   sequence and goes into the feed, the POS's own included; a losing
//!   change is kept (`losing`), for the conflict screen of the back office.
//! - Idempotent by `change_id`: a change sent again answers its first
//!   result and is stored once.
//! - A change of a key pili-api does not know (never in a catalog, never
//!   created by an applied `_create`) is `invalid`, and so is a `_create`
//!   whose parent (an item's category, a group's item, an option's group)
//!   it does not know. An applied `_create` stamps the clock of every field
//!   of the entity it carries, and its nested groups and options are known.
//! - A `superseded` or `invalid` result of a field pili-api holds carries
//!   `current`: the field's winning value and the instant of its change
//!   (proposal A). `GET /catalog` carries `clocks`, the instant of each
//!   field's last change keyed `<entity>:<key>:<field>` (proposal D).
//! - `catalog_version` is the content hash of the catalog
//!   (`pos_catalog::hash` of its neutral shape), as the POS computes it.
//! - No catalog yet: `GET /catalog` answers 404 `{"error": "no_catalog"}`.
//!   A `PUT /catalog` then stores it whole (its fields stamped with
//!   `exported_at`); onto an existing catalog it is turned into per-field
//!   changes stamped with `exported_at` and answers the `applied` /
//!   `superseded` counts.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, FixedOffset};
use serde_json::{Value, json};

use crate::{Inner, has_nul, rfc3339};

/// The most changes of one `POST /catalog/changes`.
pub const MAX_CHANGES: usize = 200;
/// How far in the future a `changed_at` may be before it is clamped.
const FUTURE_TOLERANCE_SECS: i64 = 120;

const ENTITIES: [&str; 4] = ["category", "item", "group", "option"];
const VAT: [&str; 5] = ["A", "B", "C", "D", "X"];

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
    /// The catalog as pili-api holds it now (`None`: never sent).
    pub current: Option<Value>,
    /// The last `version` given.
    pub head: i64,
    /// The applied changes, in version order.
    pub feed: Vec<Value>,
    /// Every change received by `POST /catalog/changes`, repeats included.
    pub received: Vec<Value>,
    /// The changes that lost to a later one of the same field.
    pub losing: Vec<Value>,
    pub clocks: BTreeMap<(String, String, String), Clock>,
    /// The first result of each `change_id`.
    pub results: BTreeMap<String, Value>,
    /// The (entity, key) pili-api knows.
    pub known: BTreeSet<(String, String)>,
    /// The last number given to a dashboard change without a `change_id`.
    pub dashboard_seq: u64,
}

/// The content id of a catalog: the hash the POS computes, or a counter
/// for a body that is not a neutral catalog.
fn content_version(catalog: &Value, n: usize) -> String {
    serde_json::from_value::<pos_catalog::Catalog>(catalog.clone())
        .map_or_else(|_| format!("v{n}"), |c| pos_catalog::hash(&c))
}

/// The parent of an entity as (entity, field of a `_create` value).
fn parent_of(entity: &str) -> Option<(&'static str, &'static str)> {
    match entity {
        "item" => Some(("category", "category_key")),
        "group" => Some(("item", "item_key")),
        "option" => Some(("group", "group_key")),
        _ => None,
    }
}

/// The synced fields of one entity's `_create` value (its nested groups
/// and options included), as (entity, key, field).
fn create_fields(entity: &str, whole: &Value) -> BTreeMap<(String, String, String), Value> {
    let catalog = match entity {
        "category" => json!({ "categories": [whole] }),
        "item" => json!({ "items": [whole] }),
        "group" => json!({ "items": [{ "key": "", "groups": [whole] }] }),
        _ => json!({ "items": [{ "key": "", "groups": [{ "key": "", "options": [whole] }] }] }),
    };
    let mut fields = flatten(&catalog);
    fields.retain(|(_, key, _), _| !key.is_empty());
    for extra in ["sort_order", "active"] {
        if !whole[extra].is_null() {
            let key = whole["key"].as_str().unwrap_or_default().to_string();
            fields.insert(
                (entity.to_string(), key, extra.to_string()),
                whole[extra].clone(),
            );
        }
    }
    fields
}

fn now() -> DateTime<FixedOffset> {
    chrono::Utc::now().fixed_offset()
}

/// The check of one change; `Err` is the `invalid` message.
fn check(change: &Value) -> Result<(), String> {
    if has_nul(change) {
        return Err("a NUL character".into());
    }
    if !matches!(change["origin"].as_str(), Some("pos" | "dashboard")) {
        return Err(format!("origin {}", change["origin"]));
    }
    let entity = change["entity"].as_str().unwrap_or_default();
    if !ENTITIES.contains(&entity) {
        return Err(format!("entity {}", change["entity"]));
    }
    if change["key"].as_str().is_none_or(str::is_empty) {
        return Err("a key expected".into());
    }
    if change["author"].as_str().is_none() {
        return Err("an author expected".into());
    }
    if rfc3339(&change["changed_at"]).is_none() {
        return Err(format!(
            "changed_at is not RFC 3339: {}",
            change["changed_at"]
        ));
    }
    let field = change["field"].as_str().unwrap_or_default();
    let value = &change["value"];
    let int = |min: i64| value.as_i64().is_some_and(|v| v >= min);
    let ok = match (entity, field) {
        (_, "_create") => value.is_object() && value["key"] == change["key"],
        (_, f) if f.starts_with("names.") && f.len() > "names.".len() => {
            value.is_string() || value.is_null()
        }
        (_, "sort_order") | ("item" | "option", "price_cents") | ("group", "min") => int(0),
        (_, "active") | ("item", "on_pos" | "kitchen" | "open_price" | "sold_by_weight") => {
            value.is_boolean()
        }
        ("item" | "option", "allergens") => value.is_null() || value.is_object(),
        ("item", "vat_eat_in" | "vat_takeaway") => value.as_str().is_some_and(|v| VAT.contains(&v)),
        ("item", "category_key") => value.as_str().is_some_and(|v| !v.is_empty()),
        ("item", "code") => value.is_string() || value.is_null(),
        ("group", "max") => value.is_null() || int(1),
        _ => return Err(format!("field {field:?} of {entity}")),
    };
    if ok {
        Ok(())
    } else {
        Err(format!("value of {entity} {field}: {value}"))
    }
}

impl Inner {
    /// One change through the conflict rule; returns its result.
    pub fn submit_change(&mut self, change: &Value) -> Value {
        let Some(change_id) = change["change_id"].as_str().filter(|s| !s.is_empty()) else {
            return json!({ "change_id": change["change_id"], "version": null,
                           "outcome": "invalid", "message": "a change_id expected" });
        };
        if let Some(done) = self.catalog.results.get(change_id) {
            return done.clone();
        }
        let result = match check(change).and_then(|()| self.check_known(change)) {
            Err(message) => {
                let mut result = json!({ "change_id": change_id, "version": null,
                                         "outcome": "invalid", "message": message });
                if let Some(current) = self.current_of(change) {
                    result["current"] = current;
                }
                result
            }
            Ok(()) => self.apply_change(change_id, change),
        };
        self.catalog
            .results
            .insert(change_id.to_string(), result.clone());
        result
    }

    /// The winning value of the field `change` names, with its instant, when
    /// pili-api holds one (never for a `_create`).
    fn current_of(&self, change: &Value) -> Option<Value> {
        if change["field"] == "_create" {
            return None;
        }
        let field_id = (
            change["entity"].as_str()?.to_string(),
            change["key"].as_str()?.to_string(),
            change["field"].as_str()?.to_string(),
        );
        let clock = self.catalog.clocks.get(&field_id)?;
        Some(json!({ "value": clock.value, "changed_at": clock.changed_at.to_rfc3339() }))
    }

    /// A change names a key pili-api knows; a `_create`, a parent it knows.
    fn check_known(&self, change: &Value) -> Result<(), String> {
        let entity = change["entity"].as_str().unwrap_or_default();
        let key = change["key"].as_str().unwrap_or_default();
        let knows = |e: &str, k: &str| self.catalog.known.contains(&(e.to_string(), k.to_string()));
        if change["field"] != "_create" {
            return if knows(entity, key) {
                Ok(())
            } else {
                Err(format!("unknown {entity} {key}"))
            };
        }
        match parent_of(entity) {
            Some((parent, field)) => match change["value"][field].as_str() {
                Some(k) if knows(parent, k) => Ok(()),
                other => Err(format!(
                    "unknown parent {parent} {other:?} of {entity} {key}"
                )),
            },
            None => Ok(()),
        }
    }

    fn apply_change(&mut self, change_id: &str, change: &Value) -> Value {
        let received = now();
        let mut changed_at = rfc3339(&change["changed_at"]).unwrap_or(received);
        if changed_at > received + chrono::Duration::seconds(FUTURE_TOLERANCE_SECS) {
            changed_at = received;
        }
        let origin = change["origin"].as_str().unwrap_or_default().to_string();
        let field_id = (
            change["entity"].as_str().unwrap_or_default().to_string(),
            change["key"].as_str().unwrap_or_default().to_string(),
            change["field"].as_str().unwrap_or_default().to_string(),
        );
        let wins = self.catalog.clocks.get(&field_id).is_none_or(|old| {
            changed_at > old.changed_at
                || (changed_at == old.changed_at
                    && (origin == "dashboard" || old.origin != "dashboard"))
        });
        if !wins {
            self.catalog.losing.push(change.clone());
            let mut result = json!({ "change_id": change_id, "version": null,
                                     "outcome": "superseded",
                                     "message": "a later change of the same field already won" });
            if let Some(current) = self.current_of(change) {
                result["current"] = current;
            }
            return result;
        }
        self.catalog.head += 1;
        let version = self.catalog.head;
        let clock = Clock {
            changed_at,
            origin,
            change_id: change_id.to_string(),
            value: change["value"].clone(),
        };
        if change["field"] == "_create" {
            // Every field of the entity it carries starts at its instant.
            let entity = change["entity"].as_str().unwrap_or_default();
            for (field, value) in create_fields(entity, &change["value"]) {
                self.catalog
                    .known
                    .insert((field.0.clone(), field.1.clone()));
                let newer = self
                    .catalog
                    .clocks
                    .get(&field)
                    .is_none_or(|old| old.changed_at < changed_at);
                if newer {
                    self.catalog.clocks.insert(
                        field,
                        Clock {
                            value,
                            ..clock.clone()
                        },
                    );
                }
            }
            self.catalog
                .known
                .insert((field_id.0.clone(), field_id.1.clone()));
        }
        self.catalog.clocks.insert(field_id, clock);
        let mut stored = change.clone();
        stored["version"] = json!(version);
        stored["origin_changed_at"] = change["changed_at"].clone();
        stored["changed_at"] = json!(changed_at.to_rfc3339());
        self.catalog.feed.push(stored);
        if let Some(catalog) = self.catalog.current.as_mut() {
            materialize(catalog, change);
        }
        json!({ "change_id": change_id, "version": version, "outcome": "applied" })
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
            change["changed_at"] = json!(now().to_rfc3339());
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

    /// `POST /catalog/changes`.
    pub(crate) fn post_changes(&mut self, body: &Value) -> Result<Value, (u16, String)> {
        let Some(changes) = body["changes"].as_array() else {
            return Err((400, "changes expected".into()));
        };
        if changes.len() > MAX_CHANGES {
            return Err((413, format!("at most {MAX_CHANGES} changes")));
        }
        let mut results = Vec::with_capacity(changes.len());
        for change in changes {
            self.catalog.received.push(change.clone());
            results.push(self.submit_change(change));
        }
        Ok(json!({ "results": results }))
    }

    /// `GET /catalog/changes?after=<version>&limit=<n>`.
    pub(crate) fn list_changes(&self, after: i64, limit: usize) -> Value {
        let limit = limit.clamp(1, MAX_CHANGES);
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

    /// `GET /catalog`: `None` when pili-api has none.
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
                    json!(clock.changed_at.to_rfc3339()),
                )
            })
            .collect();
        Some(json!({
            "catalog_version": content_version(catalog, self.catalogs.len()),
            "changes_version": self.catalog.head,
            "catalog": catalog,
            "clocks": clocks,
        }))
    }

    /// `PUT /catalog` (its body already logged in `catalogs`). Public so a
    /// test can store a catalog whose answer it then loses.
    pub fn put_catalog(&mut self, body: &Value) -> Value {
        let catalog = body["catalog"].clone();
        let exported_at = body["exported_at"]
            .as_str()
            .map_or_else(|| now().to_rfc3339(), str::to_string);
        let issues = std::mem::take(&mut self.catalog_issues);
        let Some(current) = self.catalog.current.clone() else {
            // The first catalog: stored whole, each field stamped.
            let version = content_version(&catalog, self.catalogs.len());
            self.catalog.known.extend(entities(&catalog).into_keys());
            let stamp = rfc3339(&json!(exported_at)).unwrap_or_else(now);
            for (field_id, value) in flatten(&catalog) {
                self.catalog.clocks.insert(
                    field_id,
                    Clock {
                        changed_at: stamp,
                        origin: "pos".into(),
                        change_id: "baseline".into(),
                        value,
                    },
                );
            }
            self.catalog.current = Some(catalog);
            return json!({ "catalog_version": version, "changes_version": self.catalog.head,
                           "issues": issues });
        };
        // Onto an existing catalog: per-field changes stamped with exported_at.
        let (mut applied, mut superseded) = (0, 0);
        for (n, change) in diff(&current, &catalog).into_iter().enumerate() {
            let mut change = change;
            change["change_id"] = json!(format!("put-{}-{n}", self.catalogs.len()));
            change["origin"] = json!("pos");
            change["author"] = json!("catalog export");
            change["changed_at"] = json!(exported_at);
            match self.submit_change(&change)["outcome"].as_str() {
                Some("applied") => applied += 1,
                Some("superseded") => superseded += 1,
                _ => {}
            }
        }
        let version = self
            .catalog
            .current
            .as_ref()
            .map_or_else(String::new, |c| content_version(c, self.catalogs.len()));
        json!({ "catalog_version": version, "changes_version": self.catalog.head,
                "issues": issues, "applied": applied, "superseded": superseded })
    }
}

impl Inner {
    /// pili-api already holds `catalog` (made in the dashboard), every field
    /// last changed at `at` (`None`: no instant, as before proposal D).
    pub fn hold_catalog(&mut self, catalog: Value, at: Option<DateTime<FixedOffset>>) {
        self.catalog.known.extend(entities(&catalog).into_keys());
        if let Some(at) = at {
            for (field_id, value) in flatten(&catalog) {
                self.catalog.clocks.insert(
                    field_id,
                    Clock {
                        changed_at: at,
                        origin: "dashboard".into(),
                        change_id: "held".into(),
                        value,
                    },
                );
            }
        }
        self.catalog.current = Some(catalog);
    }
}

/// The `/mock/catalog...` control routes of v1.1 (`segments` after
/// `/mock/`); `None` when the route is not one of them.
pub(crate) fn control(
    mock: &crate::PiliApiMock,
    method: &str,
    segments: &[&str],
    body: Value,
) -> Option<(u16, Value)> {
    match (method, segments) {
        ("PUT", ["catalog"]) => {
            // pili-api already holds a catalog (made in the dashboard).
            let mut inner = mock.inner();
            inner.hold_catalog(body, None);
            Some((200, json!({ "changes_version": inner.catalog.head })))
        }
        ("POST", ["catalog", "changes"]) => {
            let changes = match (&body["change"], &body["changes"]) {
                (Value::Object(_), _) => vec![body["change"].clone()],
                (_, Value::Array(list)) => list.clone(),
                _ => {
                    return Some((
                        400,
                        json!({ "error": "change or changes expected",
                                "message": "change or changes expected" }),
                    ));
                }
            };
            let results: Vec<Value> = changes
                .into_iter()
                .map(|c| mock.dashboard_change(c))
                .collect();
            Some((200, json!({ "results": results })))
        }
        ("POST", ["catalog", "feed"]) => {
            // Raw feed entries, past every check (fault injection).
            let list = match (&body["change"], &body["changes"]) {
                (Value::Object(_), _) => vec![body["change"].clone()],
                (_, Value::Array(list)) => list.clone(),
                _ => {
                    return Some((
                        400,
                        json!({ "error": "change or changes expected",
                                "message": "change or changes expected" }),
                    ));
                }
            };
            let mut inner = mock.inner();
            let versions: Vec<i64> = list.into_iter().map(|c| inner.push_raw_feed(c)).collect();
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

/// The synced fields of a neutral catalog.
fn flatten(catalog: &Value) -> BTreeMap<(String, String, String), Value> {
    let mut out = BTreeMap::new();
    let mut put = |entity: &str, obj: &Value, fields: &[(&str, Value)]| {
        let key = obj["key"].as_str().unwrap_or_default().to_string();
        if let Some(names) = obj["names"].as_object() {
            for (lang, name) in names {
                out.insert(
                    (entity.to_string(), key.clone(), format!("names.{lang}")),
                    name.clone(),
                );
            }
        }
        for (field, value) in fields {
            out.insert(
                (entity.to_string(), key.clone(), (*field).to_string()),
                value.clone(),
            );
        }
    };
    for category in catalog["categories"].as_array().into_iter().flatten() {
        put("category", category, &[]);
    }
    for item in catalog["items"].as_array().into_iter().flatten() {
        let field = |f: &str| item[f].clone();
        put(
            "item",
            item,
            &[
                ("price_cents", field("price_cents")),
                ("vat_eat_in", field("vat_eat_in")),
                ("vat_takeaway", field("vat_takeaway")),
                ("category_key", field("category_key")),
                ("on_pos", field("on_pos")),
                ("code", field("code")),
                ("allergens", field("allergens")),
                ("kitchen", field("kitchen")),
                ("open_price", field("open_price")),
                (
                    "sold_by_weight",
                    json!(item["sold_by_weight"].as_bool().unwrap_or(false)),
                ),
            ],
        );
        for group in item["groups"].as_array().into_iter().flatten() {
            put(
                "group",
                group,
                &[("min", group["min"].clone()), ("max", group["max"].clone())],
            );
            for option in group["options"].as_array().into_iter().flatten() {
                put(
                    "option",
                    option,
                    &[
                        ("price_cents", option["price_cents"].clone()),
                        ("allergens", option["allergens"].clone()),
                    ],
                );
            }
        }
    }
    out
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

/// The changes from `old` to `new`: a `_create` per new entity, a field
/// change per moved field. Nothing is deleted.
fn diff(old: &Value, new: &Value) -> Vec<Value> {
    let known = entities(old);
    let created = entities(new);
    let mut out = Vec::new();
    // Parents first; an entity nested in a created one comes with it.
    for level in ["category", "item", "group", "option"] {
        for ((entity, key), whole) in &created {
            if entity != level || known.contains_key(&(entity.clone(), key.clone())) {
                continue;
            }
            let parent_new = parent_of(entity).is_some_and(|(p, f)| {
                whole[f].as_str().is_some_and(|k| {
                    p != "category" && !known.contains_key(&(p.to_string(), k.to_string()))
                })
            });
            if !parent_new {
                out.push(
                    json!({ "entity": entity, "key": key, "field": "_create", "value": whole }),
                );
            }
        }
    }
    let before = flatten(old);
    for ((entity, key, field), value) in flatten(new) {
        if !known.contains_key(&(entity.clone(), key.clone())) {
            continue;
        }
        if before.get(&(entity.clone(), key.clone(), field.clone())) != Some(&value) {
            out.push(json!({ "entity": entity, "key": key, "field": field, "value": value }));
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
            list.push(value.clone());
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
            if value.is_null() {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn change(id: &str, origin: &str, field: &str, value: &Value, at: &str) -> Value {
        json!({ "change_id": id, "origin": origin, "author": "M", "entity": "item",
                "key": "pos-i1", "field": field, "value": value, "changed_at": at })
    }

    /// A mock that knows product `pos-i1`.
    fn knowing() -> Inner {
        let mut inner = Inner::new("t");
        inner.catalog.known.insert(("item".into(), "pos-i1".into()));
        inner
    }

    #[test]
    fn last_write_wins_per_field_and_the_dashboard_wins_a_tie() {
        let mut inner = knowing();
        let t = "2026-12-12T18:00:00+01:00";
        assert_eq!(
            inner.submit_change(&change("a", "pos", "price_cents", &json!(1), t))["version"],
            1
        );
        // Same instant: the dashboard wins over the POS ...
        assert_eq!(
            inner.submit_change(&change(
                "b",
                "dashboard",
                "price_cents",
                &json!(2),
                "2026-12-12T17:00:00Z"
            ))["outcome"],
            "applied"
        );
        // ... and the POS loses to the dashboard.
        assert_eq!(
            inner.submit_change(&change("c", "pos", "price_cents", &json!(3), t))["outcome"],
            "superseded"
        );
        // Another field is its own.
        assert_eq!(
            inner.submit_change(&change("d", "pos", "names.fr", &json!("Maki"), t))["outcome"],
            "applied"
        );
        assert_eq!(inner.catalog.losing.len(), 1);
        // The same change_id again: the first answer, stored once.
        assert_eq!(
            inner.submit_change(&change("a", "pos", "price_cents", &json!(1), t))["version"],
            1
        );
        assert_eq!(inner.catalog.feed.len(), 3);
        assert_eq!(inner.catalog.head, 3);
    }

    #[test]
    fn a_future_clock_is_clamped_to_the_receive_time() {
        let mut inner = knowing();
        let future = (chrono::Utc::now() + chrono::Duration::hours(3)).to_rfc3339();
        inner.submit_change(&change("a", "pos", "price_cents", &json!(1), &future));
        let fed = &inner.catalog.feed[0];
        assert_eq!(fed["origin_changed_at"], json!(future));
        let effective = rfc3339(&fed["changed_at"]).unwrap();
        assert!(effective <= chrono::Utc::now() + chrono::Duration::seconds(1));
        // A dashboard edit made now beats it.
        let now = chrono::Utc::now().to_rfc3339();
        assert_eq!(
            inner.submit_change(&change("b", "dashboard", "price_cents", &json!(2), &now))["outcome"],
            "applied"
        );
    }

    #[test]
    fn bad_changes_are_invalid() {
        let mut inner = knowing();
        let t = "2026-12-12T18:00:00+01:00";
        for bad in [
            change("v", "pos", "vat_eat_in", &json!("E"), t),
            change("f", "pos", "colour", &json!("red"), t),
            change("o", "hubrise", "price_cents", &json!(1), t),
            change("p", "pos", "price_cents", &json!(-1), t),
            change("t", "pos", "price_cents", &json!(1), "yesterday"),
        ] {
            let result = inner.submit_change(&bad);
            assert_eq!(result["outcome"], "invalid", "{bad}");
            assert!(result["message"].is_string());
        }
        assert_eq!(inner.catalog.feed.len(), 0);
    }

    #[test]
    fn an_unknown_key_or_parent_is_invalid() {
        let mut inner = Inner::new("t");
        let t = "2026-12-12T18:00:00+01:00";
        let unknown = inner.submit_change(&change("u", "pos", "price_cents", &json!(1), t));
        assert_eq!(unknown["outcome"], "invalid");
        assert!(
            unknown["message"]
                .as_str()
                .unwrap()
                .contains("unknown item")
        );
        let orphan = json!({ "change_id": "o", "origin": "pos", "author": "M",
            "entity": "item", "key": "pos-i1", "field": "_create", "changed_at": t,
            "value": { "key": "pos-i1", "category_key": "pos-c9" } });
        assert_eq!(inner.submit_change(&orphan)["outcome"], "invalid");
        // The category first, then the product: both applied, then known.
        let category = json!({ "change_id": "c", "origin": "pos", "author": "M",
            "entity": "category", "key": "pos-c9", "field": "_create", "changed_at": t,
            "value": { "key": "pos-c9", "names": { "fr": "Boissons" }, "visible": true } });
        assert_eq!(inner.submit_change(&category)["outcome"], "applied");
        let mut item = orphan.clone();
        item["change_id"] = json!("o2");
        assert_eq!(inner.submit_change(&item)["outcome"], "applied");
        assert_eq!(
            inner.submit_change(&change("u2", "pos", "price_cents", &json!(1), t))["outcome"],
            "applied"
        );
    }

    #[test]
    fn a_create_stamps_every_field_of_its_entity() {
        let mut inner = Inner::new("t");
        inner
            .catalog
            .known
            .insert(("category".into(), "pos-c1".into()));
        let t = "2026-12-12T18:00:00+01:00";
        let create = json!({ "change_id": "k", "origin": "pos", "author": "M",
            "entity": "item", "key": "pos-i1", "field": "_create", "changed_at": t,
            "value": { "key": "pos-i1", "category_key": "pos-c1", "names": { "fr": "Maki" },
                       "price_cents": 650, "sort_order": 3, "active": false,
                       "groups": [{ "key": "pos-g2", "names": {}, "min": 0, "max": 1,
                                    "options": [{ "key": "pos-g2|pos-o3", "price_cents": 0 }] }] } });
        assert_eq!(inner.submit_change(&create)["outcome"], "applied");
        for field in [
            "names.fr",
            "price_cents",
            "sort_order",
            "active",
            "category_key",
        ] {
            let clock = &inner.catalog.clocks[&("item".into(), "pos-i1".into(), field.into())];
            assert_eq!(clock.change_id, "k", "{field}");
        }
        assert!(inner.catalog.clocks.contains_key(&(
            "option".into(),
            "pos-g2|pos-o3".into(),
            "price_cents".into()
        )));
        assert!(
            inner
                .catalog
                .known
                .contains(&("option".into(), "pos-g2|pos-o3".into()))
        );
        // An older change of a field the create set loses to it.
        let older = change(
            "old",
            "dashboard",
            "price_cents",
            &json!(1),
            "2026-12-12T16:00:00Z",
        );
        assert_eq!(inner.submit_change(&older)["outcome"], "superseded");
    }

    #[test]
    fn a_lost_change_carries_the_winning_value_and_the_catalog_its_clocks() {
        let mut inner = knowing();
        inner.catalog.current = Some(json!({ "categories": [], "items": [
            { "key": "pos-i1", "names": { "fr": "Maki" }, "price_cents": 1 }] }));
        let t = "2026-12-12T18:00:00+01:00";
        inner.submit_change(&change("d", "dashboard", "price_cents", &json!(5), t));
        let lost = inner.submit_change(&change(
            "p",
            "pos",
            "price_cents",
            &json!(4),
            "2026-12-12T16:00:00Z",
        ));
        assert_eq!(lost["outcome"], "superseded");
        assert_eq!(lost["current"]["value"], 5);
        assert_eq!(rfc3339(&lost["current"]["changed_at"]), rfc3339(&json!(t)));
        // A refused value of a field pili-api holds carries it too.
        let bad = inner.submit_change(&change("b", "pos", "price_cents", &json!(-1), t));
        assert_eq!(
            (bad["outcome"].as_str(), &bad["current"]["value"]),
            (Some("invalid"), &json!(5))
        );
        let catalog = inner.get_catalog().unwrap();
        assert_eq!(
            rfc3339(&catalog["clocks"]["item:pos-i1:price_cents"]),
            rfc3339(&json!(t))
        );
    }
}
