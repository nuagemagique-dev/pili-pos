//! The local write of the menu changes pulled from pili-api (contract v1.1, section 5; step 3):
//! the [`Applier`] of `pos_pili_api::catalog_pull`, which has already decided that the change
//! wins (last write wins per field) and journals it.
//!
//! - The same rules as the menu editor (`menu_admin`): names (the establishment's language
//!   required, 60 characters, known languages), prices 0 to 9 999,99 EUR, VAT letters
//!   `A`/`B`/`C`/`D`/`X`, sort order, product codes (12 characters, and not already held by
//!   another active product), a weighed price is never a free price, a group stays on its
//!   product and an option in its group. The same queries write the rows, and every write is
//!   one `menu_change_log` row whose `changed_by` is `pili-api:<author>`. Allergens go through
//!   the allergen code path (`allergen_change_log`, the same author).
//! - Never the POS's own rows (the gift voucher product, its system category): refused.
//! - A product's takeaway label: when the dine-in label changes on a product without its own
//!   takeaway label, the old label is kept as its takeaway label, so the label that applies to
//!   takeaway stays what pili-api holds (it is a field of its own there).
//! - Order lines keep their own name, price, VAT label and department (AM art. 44): nothing here
//!   reads or writes an order, an open one included.

use std::sync::Arc;

use pos_core::allergen::AllergenSet;
use pos_db::queries::allergens::{self, Entity as AllergenEntity};
use pos_db::queries::menu_admin::{
    self as q, AdminCategory, AdminGroup, AdminOption, AdminProduct, Names,
};
use pos_pili_api::catalog_pull::{Applied, Applier, Remote};
use pos_pili_api::keys::{Entity, SYSTEM_CATEGORY_ID};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use crate::commands::menu_admin::{
    clean_code, clean_names, clean_price, clean_sort, clean_vat, invalid, parent_fixed,
};
use crate::events::{EngineEvent, EventSink, MenuChanged};

/// The longest author kept in `changed_by`.
const AUTHOR_MAX: usize = 60;

/// Refuse the change with the validation message.
macro_rules! check {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(message) => return Ok(Applied::Reject(message)),
        }
    };
}

/// The engine's write of the pulled menu changes.
pub(crate) struct MenuApplier {
    /// The establishment's language: its name is required.
    fiscal: String,
    events: Arc<dyn EventSink>,
}

impl MenuApplier {
    pub(crate) fn new(fiscal: String, events: Arc<dyn EventSink>) -> Self {
        Self { fiscal, events }
    }
}

impl Applier for MenuApplier {
    fn apply(&self, tx: &Connection, change: &Remote<'_>) -> pos_pili_api::Result<Applied> {
        let author: String = change.author.chars().take(AUTHOR_MAX).collect();
        let by = format!("pili-api:{author}");
        let w = Writer {
            tx,
            fiscal: &self.fiscal,
            by: &by,
        };
        let outcome = if change.field == pos_pili_api::changes::CREATE {
            w.create(change.entity, change.key, change.value, None)
        } else {
            w.field(change.entity, change.key, change.field, change.value)
        };
        Ok(outcome?)
    }

    fn menu_changed(&self, conn: &Connection, applied: usize) {
        // An online order waiting for a product the dashboard just made can go on.
        match pos_hubrise::webshop::re_resolve_pending(conn) {
            Ok(0) => {}
            Ok(released) => {
                tracing::info!(released, "online orders resolved again");
                self.events.emit(crate::events::event_for_pull(
                    pos_pili_api::poller::PollReport {
                        orders: released,
                        ..Default::default()
                    },
                ));
            }
            Err(e) => tracing::warn!(error = %e, "online orders not resolved again"),
        }
        tracing::info!(applied, "menu changes from pili-api applied");
        self.events.emit(EngineEvent::MenuChanged(MenuChanged {
            applied,
            sold_out: 0,
        }));
    }

    fn sold_out_changed(&self, _conn: &Connection, applied: usize) {
        // Only the sold-out marks of the grid: no editor notice, and no
        // online order waits for a sold-out state.
        tracing::info!(applied, "sold-outs from the dashboard applied");
        self.events.emit(EngineEvent::MenuChanged(MenuChanged {
            applied: 0,
            sold_out: applied,
        }));
    }
}

/// What every creation carries, checked.
struct New<'a> {
    key: &'a str,
    value: &'a Value,
    names: Names,
    sort_order: i32,
    active: bool,
}

struct Writer<'a> {
    tx: &'a Connection,
    fiscal: &'a str,
    by: &'a str,
}

fn id_by_key(tx: &Connection, entity: Entity, key: &str) -> rusqlite::Result<Option<i64>> {
    let table = match entity {
        Entity::Category => "categories",
        Entity::Item => "menu_items",
        Entity::Group => "modifier_groups",
        Entity::Option => "modifiers",
    };
    tx.query_row(
        &format!("SELECT id FROM {table} WHERE external_id = ?1"),
        params![key],
        |r| r.get(0),
    )
    .optional()
}

fn int(field: &str, value: &Value) -> Result<i64, String> {
    value.as_i64().ok_or_else(|| invalid(field))
}

fn int32(field: &str, value: &Value) -> Result<i32, String> {
    int(field, value).and_then(|v| i32::try_from(v).map_err(|_| invalid(field)))
}

fn boolean(field: &str, value: &Value) -> Result<bool, String> {
    value.as_bool().ok_or_else(|| invalid(field))
}

/// An optional flag of a creation: absent or null takes `default`; anything but a boolean is
/// refused (never read as false).
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "the default of a JSON flag is a boolean"
)]
fn flag(field: &str, value: &Value, default: bool) -> Result<bool, String> {
    if value.is_null() {
        Ok(default)
    } else {
        boolean(field, value)
    }
}

fn letter<'v>(field: &str, value: &'v Value) -> Result<&'v str, String> {
    value.as_str().ok_or_else(|| invalid(field))
}

/// `names.<lang>` set to a string, or removed by null.
fn with_name(names: &Names, field: &str, value: &Value) -> Result<Names, String> {
    let lang = field.strip_prefix("names.").unwrap_or_default();
    let mut out = names.clone();
    match value {
        Value::Null => {
            out.remove(lang);
        }
        Value::String(s) => {
            out.insert(lang.to_string(), s.clone());
        }
        _ => return Err(invalid("name")),
    }
    Ok(out)
}

fn names_of(value: &Value) -> Result<Names, String> {
    if value.is_null() {
        return Ok(Names::new());
    }
    serde_json::from_value(value.clone()).map_err(|_| invalid("names"))
}

/// `null` (no information) or `{contains, may_contain}` with known codes.
fn allergens_of(value: &Value) -> Result<Option<AllergenSet>, String> {
    if value.is_null() {
        return Ok(None);
    }
    let set: AllergenSet =
        serde_json::from_value(value.clone()).map_err(|_| invalid("allergens"))?;
    if let Some(code) = set.first_unknown() {
        return Err(crate::commands::errors::coded(
            crate::commands::errors::ALLERGEN_UNKNOWN,
            &[("code", &code)],
        ));
    }
    Ok(Some(set))
}

/// A group's maximum: at least 1, as the menu editor takes it. `null` (no maximum) is refused:
/// the editor has no such value, so a group stored without one could not be saved there again.
fn group_max(value: &Value) -> Result<i32, String> {
    let max = int32("max_select", value)?;
    if max < 1 {
        return Err(invalid("max_select"));
    }
    Ok(max)
}

fn check_group(min: i32, max: i32) -> Result<(), String> {
    if min < 0 || (max >= 1 && min > max) {
        return Err(invalid("min_select"));
    }
    Ok(())
}

/// A product row with where it is sold, as logged.
fn product_log((p, on_pos): (&AdminProduct, bool)) -> rusqlite::Result<String> {
    let mut value = serde_json::to_value(p).map_err(json_err)?;
    value["on_pos"] = on_pos.into();
    Ok(value.to_string())
}

fn json_err(e: serde_json::Error) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(e))
}

fn to_json<T: serde::Serialize>(value: &T) -> rusqlite::Result<String> {
    serde_json::to_string(value).map_err(json_err)
}

impl Writer<'_> {
    fn log(
        &self,
        entity_type: &str,
        id: i64,
        before: Option<&str>,
        after: &str,
    ) -> rusqlite::Result<()> {
        q::log_change(self.tx, entity_type, id, before, after, self.by)
    }

    /// Whether another active product holds `code`.
    fn code_taken(&self, code: Option<&str>, id: i64) -> rusqlite::Result<bool> {
        let Some(code) = code else {
            return Ok(false);
        };
        self.tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM menu_items WHERE code = ?1 AND id <> ?2 AND active = 1)",
            params![code, id],
            |r| r.get(0),
        )
    }

    /// A category products may hang from: a menu category of the editor.
    fn category_for_items(&self, key: &str) -> rusqlite::Result<Result<i64, Applied>> {
        let Some(id) = id_by_key(self.tx, Entity::Category, key)? else {
            return Ok(Err(Applied::Hold(format!("category {key} not here yet"))));
        };
        if id == SYSTEM_CATEGORY_ID || q::get_category(self.tx, id)?.is_none() {
            return Ok(Err(Applied::Reject(format!(
                "category {key} takes no product"
            ))));
        }
        Ok(Ok(id))
    }

    fn allergens(
        &self,
        entity: AllergenEntity,
        id: i64,
        value: &Value,
    ) -> rusqlite::Result<Applied> {
        let set = check!(allergens_of(value));
        let changed =
            allergens::write(self.tx, entity, id, set.as_ref(), "catalog", Some(self.by))?;
        Ok(if changed {
            Applied::Done
        } else {
            Applied::Same
        })
    }

    fn field(
        &self,
        entity: Entity,
        key: &str,
        field: &str,
        value: &Value,
    ) -> rusqlite::Result<Applied> {
        let Some(id) = id_by_key(self.tx, entity, key)? else {
            return Ok(Applied::Unknown);
        };
        match entity {
            Entity::Category => self.category_field(id, field, value),
            Entity::Item => self.item_field(id, field, value),
            Entity::Group => self.group_field(id, field, value),
            Entity::Option => self.option_field(id, field, value),
        }
    }

    fn category_field(&self, id: i64, field: &str, value: &Value) -> rusqlite::Result<Applied> {
        if id == SYSTEM_CATEGORY_ID {
            return Ok(Applied::Reject("a system category of the POS".into()));
        }
        let Some(before) = q::get_category(self.tx, id)? else {
            return Ok(Applied::Reject("a category the POS does not edit".into()));
        };
        let mut after = before.clone();
        match field {
            f if f.starts_with("names.") => {
                let names = check!(with_name(&before.names, f, value));
                after.names = check!(clean_names(&names, self.fiscal));
            }
            "sort_order" => {
                after.sort_order = check!(int32("sort_order", value).and_then(clean_sort));
            }
            "active" => after.active = check!(boolean("active", value)),
            other => return Ok(Applied::Reject(format!("field {other} of a category"))),
        }
        if after == before {
            return Ok(Applied::Same);
        }
        q::write_category(self.tx, &after)?;
        self.log(q::CATEGORY, id, Some(&to_json(&before)?), &to_json(&after)?)?;
        Ok(Applied::Done)
    }

    fn item_field(&self, id: i64, field: &str, value: &Value) -> rusqlite::Result<Applied> {
        let Some((before, on_pos)) = q::get_product_row(self.tx, id)? else {
            return Ok(Applied::Reject("a system product of the POS".into()));
        };
        if before.category_id == SYSTEM_CATEGORY_ID {
            return Ok(Applied::Reject("a system product of the POS".into()));
        }
        let mut after = before.clone();
        let mut on = on_pos;
        match field {
            f if f.starts_with("names.") => {
                let names = check!(with_name(&before.names, f, value));
                after.names = check!(clean_names(&names, self.fiscal));
            }
            "price_cents" => {
                after.price_cents =
                    check!(int("price_cents", value).and_then(|p| clean_price("price_cents", p)));
            }
            "vat_eat_in" => {
                let vat = check!(letter("vat_code", value).and_then(|v| clean_vat("vat_code", v)));
                if before.vat_code_takeaway.is_none() && vat != before.vat_code {
                    // The takeaway label that applied stays the one pili-api holds.
                    after.vat_code_takeaway = Some(before.vat_code.clone());
                }
                after.vat_code = vat;
            }
            "vat_takeaway" => {
                after.vat_code_takeaway = Some(check!(
                    letter("vat_code_takeaway", value)
                        .and_then(|v| clean_vat("vat_code_takeaway", v))
                ));
            }
            "category_key" => {
                let key = check!(letter("category_id", value));
                after.category_id = match self.category_for_items(key)? {
                    Ok(id) => id,
                    Err(outcome) => return Ok(outcome),
                };
            }
            "sort_order" => {
                after.sort_order = check!(int32("sort_order", value).and_then(clean_sort));
            }
            "active" => after.active = check!(boolean("active", value)),
            "on_pos" => on = check!(boolean("on_pos", value)),
            "kitchen" => after.kitchen_printer = check!(boolean("kitchen_printer", value)),
            "open_price" => after.open_price = check!(boolean("open_price", value)),
            "sold_by_weight" => after.sold_by_weight = check!(boolean("sold_by_weight", value)),
            "code" => {
                let code = match value {
                    Value::Null => None,
                    Value::String(s) => check!(clean_code(Some(s))),
                    _ => return Ok(Applied::Reject(invalid("code"))),
                };
                after.code = code;
            }
            "allergens" => return self.allergens(AllergenEntity::MenuItem, id, value),
            other => return Ok(Applied::Reject(format!("field {other} of a product"))),
        }
        if after.open_price && after.sold_by_weight {
            return Ok(Applied::Reject(invalid("sold_by_weight")));
        }
        if !after.sold_by_weight {
            after.scale_tare_grams = None;
        }
        // A code is unique among the active products: checked when it changes and when the
        // product comes back.
        let reactivated = after.active && !before.active;
        if (after.code != before.code || reactivated)
            && after.active
            && self.code_taken(after.code.as_deref(), id)?
        {
            return Ok(Applied::Reject(format!(
                "code {} already used by another product",
                after.code.as_deref().unwrap_or_default()
            )));
        }
        if after == before && on == on_pos {
            return Ok(Applied::Same);
        }
        q::write_product(self.tx, &after)?;
        if on != on_pos {
            self.tx.execute(
                "UPDATE menu_items SET on_pos = ?2 WHERE id = ?1",
                params![id, on],
            )?;
        }
        self.log(
            q::PRODUCT,
            id,
            Some(&product_log((&before, on_pos))?),
            &product_log((&after, on))?,
        )?;
        Ok(Applied::Done)
    }

    /// Whether the product `item_id` is one of the POS's own.
    fn system_item(&self, item_id: i64) -> rusqlite::Result<bool> {
        Ok(self
            .tx
            .query_row(
                "SELECT category_id = ?2 OR COALESCE(external_id LIKE 'pili:%', 0)
                 FROM menu_items WHERE id = ?1",
                params![item_id, SYSTEM_CATEGORY_ID],
                |r| r.get::<_, bool>(0),
            )
            .optional()?
            .unwrap_or(true))
    }

    fn group_field(&self, id: i64, field: &str, value: &Value) -> rusqlite::Result<Applied> {
        let Some(before) = q::get_group(self.tx, id)? else {
            return Ok(Applied::Unknown);
        };
        if self.system_item(before.menu_item_id)? {
            return Ok(Applied::Reject("a system product of the POS".into()));
        }
        let mut after = before.clone();
        match field {
            f if f.starts_with("names.") => {
                let names = check!(with_name(&before.names, f, value));
                after.names = check!(clean_names(&names, self.fiscal));
            }
            "min" => after.min_select = check!(int32("min_select", value)),
            "max" => after.max_select = check!(group_max(value)),
            "sort_order" => {
                after.sort_order = check!(int32("sort_order", value).and_then(clean_sort));
            }
            "active" => after.active = check!(boolean("active", value)),
            "item_key" => return Ok(Applied::Reject(parent_fixed("modifier_group"))),
            other => return Ok(Applied::Reject(format!("field {other} of a group"))),
        }
        check!(check_group(after.min_select, after.max_select));
        if after == before {
            return Ok(Applied::Same);
        }
        q::write_group(self.tx, &after)?;
        self.log(q::GROUP, id, Some(&to_json(&before)?), &to_json(&after)?)?;
        Ok(Applied::Done)
    }

    fn option_field(&self, id: i64, field: &str, value: &Value) -> rusqlite::Result<Applied> {
        let Some(before) = q::get_option(self.tx, id)? else {
            return Ok(Applied::Unknown);
        };
        let item: i64 = self.tx.query_row(
            "SELECT menu_item_id FROM modifier_groups WHERE id = ?1",
            params![before.group_id],
            |r| r.get(0),
        )?;
        if self.system_item(item)? {
            return Ok(Applied::Reject("a system product of the POS".into()));
        }
        let mut after = before.clone();
        match field {
            f if f.starts_with("names.") => {
                let names = check!(with_name(&before.names, f, value));
                after.names = check!(clean_names(&names, self.fiscal));
            }
            "price_cents" => {
                after.price_cents =
                    check!(int("price_cents", value).and_then(|p| clean_price("price_cents", p)));
            }
            "sort_order" => {
                after.sort_order = check!(int32("sort_order", value).and_then(clean_sort));
            }
            "active" => after.active = check!(boolean("active", value)),
            "allergens" => return self.allergens(AllergenEntity::Modifier, id, value),
            "group_key" => return Ok(Applied::Reject(parent_fixed("modifier"))),
            other => return Ok(Applied::Reject(format!("field {other} of an option"))),
        }
        if after == before {
            return Ok(Applied::Same);
        }
        q::write_option(self.tx, &after)?;
        self.log(q::OPTION, id, Some(&to_json(&before)?), &to_json(&after)?)?;
        Ok(Applied::Done)
    }

    /// A new row under the given key (`parent`: the row a nested group or option hangs from).
    fn create(
        &self,
        entity: Entity,
        key: &str,
        value: &Value,
        parent: Option<i64>,
    ) -> rusqlite::Result<Applied> {
        if key.is_empty() || key.starts_with("pili:") {
            return Ok(Applied::Reject("a key of the POS's own rows".into()));
        }
        if id_by_key(self.tx, entity, key)?.is_some() {
            return Ok(Applied::Reject(format!("key {key} already used")));
        }
        let sort_order = if value["sort_order"].is_null() {
            0
        } else {
            check!(int32("sort_order", &value["sort_order"]).and_then(clean_sort))
        };
        let new = New {
            key,
            value,
            names: check!(names_of(&value["names"]).and_then(|n| clean_names(&n, self.fiscal))),
            sort_order,
            active: check!(flag("active", &value["active"], true)),
        };
        match entity {
            Entity::Category => self.create_category(new),
            Entity::Item => self.create_item(new),
            Entity::Group => match self.parent_of(parent, Entity::Item, &value["item_key"])? {
                Ok(item_id) => self.create_group(new, item_id),
                Err(outcome) => Ok(outcome),
            },
            Entity::Option => match self.parent_of(parent, Entity::Group, &value["group_key"])? {
                Ok(group_id) => self.create_option(new, group_id),
                Err(outcome) => Ok(outcome),
            },
        }
    }

    /// The row a new group or option hangs from: the given one (nested in a creation), else the
    /// one its value names; held while that one is not here.
    fn parent_of(
        &self,
        parent: Option<i64>,
        entity: Entity,
        key: &Value,
    ) -> rusqlite::Result<Result<i64, Applied>> {
        if let Some(id) = parent {
            return Ok(Ok(id));
        }
        let Some(key) = key.as_str() else {
            return Ok(Err(Applied::Reject(invalid(entity.as_str()))));
        };
        Ok(match id_by_key(self.tx, entity, key)? {
            Some(id) => Ok(id),
            None => Err(Applied::Hold(format!(
                "{} {key} not here yet",
                entity.as_str()
            ))),
        })
    }

    fn create_category(&self, new: New<'_>) -> rusqlite::Result<Applied> {
        let after = AdminCategory {
            id: 0,
            names: new.names,
            sort_order: new.sort_order,
            color: None,
            active: new.active,
        };
        let hidden = !check!(flag("visible", &new.value["visible"], true));
        let id = q::write_category(self.tx, &after)?;
        self.tx.execute(
            "UPDATE categories SET external_id = ?2, hidden = ?3 WHERE id = ?1",
            params![id, new.key, hidden],
        )?;
        let mut logged = serde_json::to_value(AdminCategory { id, ..after }).map_err(json_err)?;
        logged["key"] = new.key.into();
        logged["hidden"] = hidden.into();
        self.log(q::CATEGORY, id, None, &logged.to_string())?;
        Ok(Applied::Done)
    }

    fn create_group(&self, new: New<'_>, item_id: i64) -> rusqlite::Result<Applied> {
        if self.system_item(item_id)? {
            return Ok(Applied::Reject("a system product of the POS".into()));
        }
        let value = new.value;
        let min = if value["min"].is_null() {
            0
        } else {
            check!(int32("min_select", &value["min"]))
        };
        let max = check!(group_max(&value["max"]));
        check!(check_group(min, max));
        let after = AdminGroup {
            id: 0,
            menu_item_id: item_id,
            names: new.names,
            min_select: min,
            max_select: max,
            sort_order: new.sort_order,
            active: new.active,
        };
        let id = q::write_group(self.tx, &after)?;
        self.tx.execute(
            "UPDATE modifier_groups SET external_id = ?2 WHERE id = ?1",
            params![id, new.key],
        )?;
        let mut logged = serde_json::to_value(AdminGroup { id, ..after }).map_err(json_err)?;
        logged["key"] = new.key.into();
        self.log(q::GROUP, id, None, &logged.to_string())?;
        for option in value["options"].as_array().into_iter().flatten() {
            let option_key = option["key"].as_str().unwrap_or_default();
            let outcome = self.create(Entity::Option, option_key, option, Some(id))?;
            if outcome != Applied::Done {
                return Ok(outcome);
            }
        }
        Ok(Applied::Done)
    }

    fn create_option(&self, new: New<'_>, group_id: i64) -> rusqlite::Result<Applied> {
        let item: i64 = self.tx.query_row(
            "SELECT menu_item_id FROM modifier_groups WHERE id = ?1",
            params![group_id],
            |r| r.get(0),
        )?;
        if self.system_item(item)? {
            return Ok(Applied::Reject("a system product of the POS".into()));
        }
        let value = new.value;
        let price = check!(
            int("price_cents", &value["price_cents"]).and_then(|p| clean_price("price_cents", p))
        );
        let allergens = check!(allergens_of(&value["allergens"]));
        let after = AdminOption {
            id: 0,
            group_id,
            names: new.names,
            price_cents: price,
            sort_order: new.sort_order,
            active: new.active,
        };
        let id = q::write_option(self.tx, &after)?;
        self.tx.execute(
            "UPDATE modifiers SET external_id = ?2 WHERE id = ?1",
            params![id, new.key],
        )?;
        if let Some(set) = &allergens {
            allergens::write(
                self.tx,
                AllergenEntity::Modifier,
                id,
                Some(set),
                "catalog",
                Some(self.by),
            )?;
        }
        let mut logged = serde_json::to_value(AdminOption { id, ..after }).map_err(json_err)?;
        logged["key"] = new.key.into();
        logged["allergens"] = serde_json::to_value(&allergens).map_err(json_err)?;
        self.log(q::OPTION, id, None, &logged.to_string())?;
        Ok(Applied::Done)
    }

    fn create_item(&self, new: New<'_>) -> rusqlite::Result<Applied> {
        let New {
            key,
            value,
            names,
            sort_order,
            active,
        } = new;
        let category_key = check!(letter("category_id", &value["category_key"]));
        let category_id = match self.category_for_items(category_key)? {
            Ok(id) => id,
            Err(outcome) => return Ok(outcome),
        };
        let price = check!(
            int("price_cents", &value["price_cents"]).and_then(|p| clean_price("price_cents", p))
        );
        let vat =
            check!(letter("vat_code", &value["vat_eat_in"]).and_then(|v| clean_vat("vat_code", v)));
        let vat_takeaway = match &value["vat_takeaway"] {
            Value::Null => None,
            v => Some(check!(
                letter("vat_code_takeaway", v).and_then(|v| clean_vat("vat_code_takeaway", v))
            )),
        };
        let code = match &value["code"] {
            Value::Null => None,
            Value::String(s) => check!(clean_code(Some(s))),
            _ => return Ok(Applied::Reject(invalid("code"))),
        };
        let open_price = check!(flag("open_price", &value["open_price"], false));
        let sold_by_weight = check!(flag("sold_by_weight", &value["sold_by_weight"], false));
        let kitchen = check!(flag("kitchen_printer", &value["kitchen"], true));
        if open_price && sold_by_weight {
            return Ok(Applied::Reject(invalid("sold_by_weight")));
        }
        if active && self.code_taken(code.as_deref(), 0)? {
            return Ok(Applied::Reject(format!(
                "code {} already used by another product",
                code.as_deref().unwrap_or_default()
            )));
        }
        let allergens = check!(allergens_of(&value["allergens"]));
        // A dashboard creation is sold online only until someone puts it on the till.
        let on_pos = check!(flag("on_pos", &value["on_pos"], false));
        let kind = match &value["kind"] {
            Value::Null => "product",
            Value::String(k) if k == "product" || k == "charge" => k.as_str(),
            _ => return Ok(Applied::Reject(invalid("kind"))),
        };
        let after = AdminProduct {
            id: 0,
            category_id,
            names,
            price_cents: price,
            vat_code: vat,
            vat_code_takeaway: vat_takeaway,
            kitchen_printer: kitchen,
            code,
            open_price,
            sold_by_weight,
            scale_tare_grams: None,
            sort_order,
            active,
        };
        let id = q::write_product(self.tx, &after)?;
        self.tx.execute(
            "UPDATE menu_items SET external_id = ?2, on_pos = ?3, kind = ?4 WHERE id = ?1",
            params![id, key, on_pos, kind],
        )?;
        if let Some(set) = &allergens {
            allergens::write(
                self.tx,
                AllergenEntity::MenuItem,
                id,
                Some(set),
                "catalog",
                Some(self.by),
            )?;
        }
        let logged = AdminProduct { id, ..after };
        let mut logged: Value =
            serde_json::from_str(&product_log((&logged, on_pos))?).map_err(json_err)?;
        logged["key"] = key.into();
        logged["kind"] = kind.into();
        logged["allergens"] = serde_json::to_value(&allergens).map_err(json_err)?;
        self.log(q::PRODUCT, id, None, &logged.to_string())?;
        for group in value["groups"].as_array().into_iter().flatten() {
            let group_key = group["key"].as_str().unwrap_or_default();
            let outcome = self.create(Entity::Group, group_key, group, Some(id))?;
            if outcome != Applied::Done {
                return Ok(outcome);
            }
        }
        Ok(Applied::Done)
    }
}
