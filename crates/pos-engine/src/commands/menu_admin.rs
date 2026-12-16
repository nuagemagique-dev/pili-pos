//! The on-screen menu editor (V11-D17, V11-D18; feature `hubrise`, which carries the schema of
//! option groups and of the product code): a manager creates and edits categories, products,
//! option groups and options at the till. The menu is the POS's own: it works offline and no
//! external catalog overwrites it (pili-api only receives it, by the manual catalog export).
//!
//! - Nothing is deleted: an entry is hidden with `active = false`.
//! - A save writes the row, its translations and one `menu_change_log` row (append-only: the
//!   row before and after as JSON, who, when) in one transaction. A save that changes nothing
//!   writes nothing.
//! - The same transaction journals each changed field for pili-api (contract v1.1, section 5;
//!   `pos_pili_api::changes`): the row gets its stable key on its first save.
//! - Order lines keep a snapshot of name, price, VAT label and department when they are added,
//!   so an edit never alters an open order or a signed event (AM art. 44). Tests prove it.

use std::collections::BTreeSet;

use pos_db::queries::menu_admin::{
    self as q, AdminCategory, AdminGroup, AdminOption, AdminProduct, ChangeRow, Names,
};
use serde::{Deserialize, Serialize};

use pos_pili_api::keys::Entity as SyncEntity;

use crate::commands::access::{self, Access};
use crate::commands::errors;
use crate::state::AppState;

/// Languages a name can be given in. German only when the establishment's language is German.
const LANGUAGES: [&str; 4] = ["fr", "nl", "en", "zh"];
/// Every language code the `languages` table holds: a stored name may carry one the till does not
/// offer (see `clean_names`).
const STORED_LANGUAGES: [&str; 5] = ["fr", "nl", "de", "en", "zh"];
/// Longest name, in characters.
const NAME_MAX: usize = 60;
/// Longest product code, in characters.
const CODE_MAX: usize = 12;
/// Highest price: 9 999,99 EUR.
const PRICE_MAX: i64 = 999_999;
const SORT_MAX: i32 = 99_999;

/// The whole menu, hidden entries included, for the editor.
#[derive(Debug, Clone, Serialize)]
pub struct MenuAdmin {
    /// The language codes a name can be given in; the first is the establishment's language,
    /// whose name is required.
    pub languages: Vec<String>,
    pub categories: Vec<AdminCategory>,
    pub products: Vec<AdminProduct>,
    pub groups: Vec<AdminGroup>,
    pub options: Vec<AdminOption>,
    /// The declared allergen lists of the products and options listed above (an entry with
    /// no row here has no information); edited with `set_allergens`.
    pub allergens: Vec<AdminAllergens>,
}

/// The declared allergen list of one product or option of the editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AdminAllergens {
    /// `menu_item` or `modifier`, as `set_allergens` takes it.
    pub entity_type: String,
    pub entity_id: i64,
    /// Allergen codes the entry contains, in Annex II order.
    pub contains: Vec<String>,
    /// Allergen codes it may contain (traces), in Annex II order.
    pub may_contain: Vec<String>,
}

/// The answer of a save: the id of the entity written and the menu as it is now.
#[derive(Debug, Clone, Serialize)]
pub struct MenuSaved {
    pub id: i64,
    pub menu: MenuAdmin,
}

/// One line of the change log, ready to show.
#[derive(Debug, Clone, Serialize)]
pub struct MenuChange {
    pub id: i64,
    /// `category`, `product`, `modifier_group` or `modifier`.
    pub entity_type: String,
    pub entity_id: i64,
    /// `create` or `update`.
    pub action: String,
    /// The name of the entry after the change (fiscal language, then French, then any).
    pub label: String,
    /// The fields that changed (all of them on a creation).
    pub changed_fields: Vec<String>,
    pub before_json: Option<String>,
    pub after_json: String,
    pub changed_by: String,
    pub changed_by_name: String,
    pub changed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveCategoryInput {
    /// `None` creates.
    pub id: Option<i64>,
    pub names: Names,
    pub sort_order: i32,
    /// `#RRGGBB` or none.
    pub color: Option<String>,
    pub active: bool,
    /// The category as the form loaded it (`menu_admin_get`); see [`merge_on_base`]. Absent
    /// (an older client): the input is written whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<AdminCategory>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent product flags of the menu editor's wire format"
)]
pub struct SaveProductInput {
    pub id: Option<i64>,
    pub category_id: i64,
    pub names: Names,
    pub price_cents: i64,
    /// `A`, `B`, `C`, `D` or `X`.
    pub vat_code: String,
    /// The label for takeaway sales; none: the dine-in label applies.
    pub vat_code_takeaway: Option<String>,
    pub kitchen_printer: bool,
    pub code: Option<String>,
    pub open_price: bool,
    /// `price_cents` is then the price per kilo.
    #[serde(default)]
    pub sold_by_weight: bool,
    /// The container's fixed tare sent to the scale, 0 to 9999 g.
    #[serde(default)]
    pub scale_tare_grams: Option<i64>,
    pub sort_order: i32,
    pub active: bool,
    /// The product as the form loaded it; see [`merge_on_base`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<AdminProduct>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveModifierGroupInput {
    pub id: Option<i64>,
    pub menu_item_id: i64,
    pub names: Names,
    pub min_select: i32,
    pub max_select: i32,
    pub sort_order: i32,
    pub active: bool,
    /// The group as the form loaded it; see [`merge_on_base`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<AdminGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveModifierInput {
    pub id: Option<i64>,
    pub group_id: i64,
    pub names: Names,
    pub price_cents: i64,
    pub sort_order: i32,
    pub active: bool,
    /// The option as the form loaded it; see [`merge_on_base`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<AdminOption>,
}

pub(crate) fn invalid(field: &str) -> String {
    errors::coded(errors::MENU_INVALID, &[("field", &field)])
}

/// A group or option may not change parent: its sync key belongs to it.
pub(crate) fn parent_fixed(entity: &str) -> String {
    errors::coded(errors::MENU_PARENT_FIXED, &[("entity", &entity)])
}

/// The entry changed since the form loaded it, on a field the form changes too.
fn changed_meanwhile(entity: &str, field: &str) -> String {
    errors::coded(
        errors::MENU_CHANGED_MEANWHILE,
        &[("entity", &entity), ("field", &field)],
    )
}

/// Three-way merge of one JSON field: `base` (what the form loaded), `mine` (what the form
/// sends), `theirs` (the row now). `Err` names the field both changed differently.
fn merge_value(
    path: &str,
    base: &serde_json::Value,
    mine: &serde_json::Value,
    theirs: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    use serde_json::Value;
    if let (Value::Object(b), Value::Object(m), Value::Object(t)) = (base, mine, theirs) {
        // Names: language by language.
        let keys: BTreeSet<&String> = b.keys().chain(m.keys()).chain(t.keys()).collect();
        let mut out = serde_json::Map::new();
        for key in keys {
            let pick = merge_value(
                &format!("{path}.{key}"),
                b.get(key).unwrap_or(&Value::Null),
                m.get(key).unwrap_or(&Value::Null),
                t.get(key).unwrap_or(&Value::Null),
            )?;
            if !pick.is_null() {
                out.insert(key.clone(), pick);
            }
        }
        return Ok(Value::Object(out));
    }
    if mine == base {
        // The form left it: the row's value stands (a newer dashboard edit included).
        Ok(theirs.clone())
    } else if theirs == base || theirs == mine {
        Ok(mine.clone())
    } else {
        Err(path.to_string())
    }
}

/// The row to write for an update: `before` (the row now) with only the fields the form changed
/// from `base` (what it loaded). A field the form changed that also changed in the row since
/// (a dashboard edit pulled meanwhile) is refused, `menu_changed_meanwhile`. Without a base (an
/// older client) the form's row is written whole, under the safety net of
/// [`guard_without_base`].
pub(crate) fn merge_on_base<T>(
    entity: &str,
    base: Option<&T>,
    after: &T,
    before: &T,
) -> Result<T, String>
where
    T: Serialize + serde::de::DeserializeOwned,
{
    let Some(base) = base else {
        return serde_json::from_value(serde_json::to_value(after).map_err(errors::internal)?)
            .map_err(errors::internal);
    };
    let as_object = |v: &T| -> Result<serde_json::Map<String, serde_json::Value>, String> {
        match serde_json::to_value(v).map_err(errors::internal)? {
            serde_json::Value::Object(map) => Ok(map),
            _ => Err(errors::internal("an entry that is not an object")),
        }
    };
    let (b, m, t) = (as_object(base)?, as_object(after)?, as_object(before)?);
    let mut out = serde_json::Map::new();
    for (field, theirs) in &t {
        if field == "id" {
            out.insert(field.clone(), theirs.clone());
            continue;
        }
        let null = serde_json::Value::Null;
        let value = merge_value(
            field,
            b.get(field).unwrap_or(&null),
            m.get(field).unwrap_or(&null),
            theirs,
        )
        .map_err(|f| changed_meanwhile(entity, &f))?;
        out.insert(field.clone(), value);
    }
    serde_json::from_value(serde_json::Value::Object(out)).map_err(errors::internal)
}

fn not_found(entity: &str, id: i64) -> String {
    errors::coded(errors::MENU_NOT_FOUND, &[("entity", &entity), ("id", &id)])
}

/// The establishment's language code (`fr`, `nl`, `de`, `en` or `zh`).
fn fiscal_language(state: &AppState) -> Result<String, String> {
    Ok(state
        .config
        .lock()
        .map_err(errors::internal)?
        .language
        .clone())
}

/// The language codes a name can be given in: the establishment's first. German is offered only
/// by a German till (it is then the first).
fn languages_of(fiscal: &str) -> Vec<String> {
    let mut out = vec![fiscal.to_string()];
    for l in LANGUAGES {
        if l != fiscal {
            out.push(l.to_string());
        }
    }
    out
}

/// Names trimmed, empty ones dropped, only known languages, no control characters, bounded.
/// The establishment's language is required.
///
/// A name in a language the till does not offer (a German name on a French till, kept from an
/// import or from a German till) is stored, so the editor sends it back unchanged on every save;
/// it is accepted as long as the code is a language of the `languages` table, and only an
/// unknown code is refused.
pub(crate) fn clean_names(input: &Names, fiscal: &str) -> Result<Names, String> {
    let allowed: BTreeSet<String> = languages_of(fiscal).into_iter().collect();
    let mut out = Names::new();
    for (lang, value) in input {
        if !allowed.contains(lang) && !STORED_LANGUAGES.contains(&lang.as_str()) {
            return Err(invalid("names"));
        }
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        if value.chars().count() > NAME_MAX || value.chars().any(char::is_control) {
            return Err(invalid("name"));
        }
        out.insert(lang.clone(), value.to_string());
    }
    if !out.contains_key(fiscal) {
        return Err(invalid("name"));
    }
    Ok(out)
}

pub(crate) fn clean_sort(sort_order: i32) -> Result<i32, String> {
    if (0..=SORT_MAX).contains(&sort_order) {
        Ok(sort_order)
    } else {
        Err(invalid("sort_order"))
    }
}

/// The tare of a product sold by weight.
fn clean_tare(tare_grams: Option<i64>) -> Result<Option<i64>, String> {
    match tare_grams {
        Some(t) if !(0..=9999).contains(&t) => Err(errors::SCALE_TARE_INVALID.into()),
        Some(t) if t > 0 => Ok(Some(t)),
        _ => Ok(None),
    }
}

pub(crate) fn clean_price(field: &str, cents: i64) -> Result<i64, String> {
    if (0..=PRICE_MAX).contains(&cents) {
        Ok(cents)
    } else {
        Err(invalid(field))
    }
}

pub(crate) fn clean_vat(field: &str, code: &str) -> Result<String, String> {
    match code {
        "A" | "B" | "C" | "D" | "X" => Ok(code.to_string()),
        _ => Err(invalid(field)),
    }
}

fn clean_color(color: Option<&str>) -> Result<Option<String>, String> {
    let Some(color) = color.map(str::trim).filter(|c| !c.is_empty()) else {
        return Ok(None);
    };
    let ok = color.len() == 7
        && color.starts_with('#')
        && color[1..].chars().all(|c| c.is_ascii_hexdigit());
    if ok {
        Ok(Some(color.to_ascii_uppercase()))
    } else {
        Err(invalid("color"))
    }
}

pub(crate) fn clean_code(code: Option<&str>) -> Result<Option<String>, String> {
    let Some(code) = code.map(str::trim).filter(|c| !c.is_empty()) else {
        return Ok(None);
    };
    if code.chars().count() > CODE_MAX || code.chars().any(char::is_control) {
        return Err(invalid("code"));
    }
    Ok(Some(code.to_string()))
}

fn read_menu(db: &rusqlite::Connection, fiscal: &str) -> Result<MenuAdmin, String> {
    let products = q::list_products(db).map_err(errors::internal)?;
    let options = q::list_options(db).map_err(errors::internal)?;
    let allergens = allergens_of(
        db,
        products.iter().map(|p| p.id),
        options.iter().map(|o| o.id),
    )?;
    Ok(MenuAdmin {
        languages: languages_of(fiscal),
        categories: q::list_categories(db).map_err(errors::internal)?,
        products,
        groups: q::list_groups(db).map_err(errors::internal)?,
        options,
        allergens,
    })
}

/// The declared allergen lists of the editor's products and options, products first, by id.
fn allergens_of(
    db: &rusqlite::Connection,
    products: impl Iterator<Item = i64>,
    options: impl Iterator<Item = i64>,
) -> Result<Vec<AdminAllergens>, String> {
    use pos_db::queries::allergens::{Entity, load_all};
    let mut out = Vec::new();
    for (entity, ids) in [
        (Entity::MenuItem, products.collect::<BTreeSet<i64>>()),
        (Entity::Modifier, options.collect::<BTreeSet<i64>>()),
    ] {
        let declared = load_all(db, entity).map_err(errors::internal)?;
        for id in ids {
            if let Some(set) = declared.get(&id) {
                out.push(AdminAllergens {
                    entity_type: entity.as_str().to_string(),
                    entity_id: id,
                    contains: set.contains.clone(),
                    may_contain: set.may_contain.clone(),
                });
            }
        }
    }
    Ok(out)
}

/// The whole menu with its names per language, hidden entries included. Manager only.
pub fn do_menu_admin_get(state: &AppState) -> Result<MenuAdmin, String> {
    access::operator(state, Access::Admin)?;
    let fiscal = fiscal_language(state)?;
    let db = state.db.lock().map_err(errors::internal)?;
    read_menu(&db, &fiscal)
}

/// The write transaction of a save, begun before the entry is read: the order pull writes the
/// dashboard's changes on its own connection (`poller_db`), so a row read before this lock could
/// be one the pull changed since, written back here as a newer till change. Under the lock the
/// entry read, merged and written is the current one.
fn write_tx(db: &rusqlite::Connection) -> Result<rusqlite::Transaction<'_>, String> {
    rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)
        .map_err(errors::internal)
}

/// Write one entity and its log row in the caller's write transaction ([`write_tx`], which
/// the caller commits); a save that changes nothing writes nothing. Returns the entity's id.
///
/// The same transaction journals the change for pili-api, one change per changed field
/// (`pos_pili_api::changes`, contract v1.1): the entity gets its stable key on its first save,
/// a creation is one `_create` change. The author is the manager's name.
#[expect(
    clippy::too_many_arguments,
    reason = "one write of the editor: the entity, its two snapshots, who, and how to write it"
)]
fn commit<T: Serialize + PartialEq>(
    tx: &rusqlite::Connection,
    entity_type: &str,
    sync: SyncEntity,
    before: Option<&T>,
    after: &T,
    user: &pos_core::user::User,
    write: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<i64>,
    entity_id_if_unchanged: i64,
    base: Base,
) -> Result<i64, String> {
    #[cfg(feature = "test-hooks")]
    crate::test_hooks::menu_before_write();
    if before == Some(after) {
        return Ok(entity_id_if_unchanged);
    }
    let synced_before = match before {
        Some(_) => pos_pili_api::changes::prepare(tx, sync, entity_id_if_unchanged)
            .map_err(errors::internal)?,
        None => None,
    };
    let id = write(tx).map_err(errors::internal)?;
    if base == Base::Missing
        && let Some(synced_before) = &synced_before
    {
        guard_without_base(tx, entity_type, sync, id, synced_before)?;
    }
    // The "after" snapshot carries the id the row got.
    let mut after_value = serde_json::to_value(after).map_err(errors::internal)?;
    after_value["id"] = id.into();
    let before_json = before
        .map(serde_json::to_string)
        .transpose()
        .map_err(errors::internal)?;
    let after_json = serde_json::to_string(&after_value).map_err(errors::internal)?;
    q::log_change(
        tx,
        entity_type,
        id,
        before_json.as_deref(),
        &after_json,
        &user.insz,
    )
    .map_err(errors::internal)?;
    let journalled = match (before, &synced_before) {
        // An existing row the sync does not know (a system row) is never journalled.
        (Some(_), None) => 0,
        _ => pos_pili_api::changes::record(tx, sync, id, synced_before.as_ref(), &user.name)
            .map_err(errors::internal)?,
    };
    tracing::info!(entity_type, id, journalled, "menu entry saved");
    Ok(id)
}

/// Whether a save carried the entry as its form loaded it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Base {
    Sent,
    /// An older client: [`guard_without_base`] applies.
    Missing,
}

impl Base {
    fn of<T>(base: Option<&T>) -> Self {
        if base.is_some() {
            Self::Sent
        } else {
            Self::Missing
        }
    }
}

/// How recent a dashboard change must be for a save without a base to be
/// refused on its field ([`guard_without_base`]).
pub const NO_BASE_WINDOW_SECS: i64 = 10 * 60;

/// The safety net of an update that carries no base (an older client, or
/// one that does not send it): once the first sync is done, a field the
/// save changes whose last change is a dashboard edit that reached this POS
/// less than [`NO_BASE_WINDOW_SECS`] ago is refused,
/// `menu_changed_meanwhile`, and nothing is written (the caller's
/// transaction is dropped). Without a base the POS cannot tell an edit from
/// a stale form, so a fresh dashboard edit is taken to be one the form
/// never showed; an older one was most likely loaded, and the save stands.
/// Fields the save leaves as the row holds them are never in question.
fn guard_without_base(
    tx: &rusqlite::Connection,
    entity_type: &str,
    sync: SyncEntity,
    id: i64,
    before: &pos_pili_api::changes::Snapshot,
) -> Result<(), String> {
    let baseline = pos_pili_api::catalog_sync::cursor(tx)
        .map_err(errors::internal)?
        .baseline;
    if baseline != pos_pili_api::catalog_sync::Baseline::Done {
        return Ok(());
    }
    let Some(after) = pos_pili_api::changes::prepare(tx, sync, id).map_err(errors::internal)?
    else {
        return Ok(());
    };
    match pos_pili_api::changes::recent_dashboard_field(tx, before, &after, NO_BASE_WINDOW_SECS)
        .map_err(errors::internal)?
    {
        Some(field) => {
            tracing::warn!(entity_type, id, %field,
                "save without a base refused: the dashboard changed the field just before");
            Err(changed_meanwhile(entity_type, &field))
        }
        None => Ok(()),
    }
}

fn saved(state: &AppState, id: i64) -> Result<MenuSaved, String> {
    // The journalled changes go out at once when pili-api is reachable.
    state.hubrise_outbox_wake.notify_one();
    let fiscal = fiscal_language(state)?;
    let db = state.db.lock().map_err(errors::internal)?;
    release_waiting_orders(state, &db);
    Ok(MenuSaved {
        id,
        menu: read_menu(&db, &fiscal)?,
    })
}

/// An online order waiting for review (a product missing from the menu)
/// is resolved again after each save: the manager adds the product here
/// and the order can be accepted at once. A failure leaves the orders
/// waiting, the save stands. Returns how many orders were released.
pub(crate) fn release_waiting_orders(state: &AppState, db: &rusqlite::Connection) -> usize {
    match pos_hubrise::webshop::re_resolve_pending(db) {
        Ok(0) => 0,
        Ok(released) => {
            tracing::info!(released, "online orders resolved again");
            state.events.emit(crate::events::event_for_pull(
                pos_pili_api::poller::PollReport {
                    orders: released,
                    ..Default::default()
                },
            ));
            released
        }
        Err(e) => {
            tracing::warn!(error = %e, "online orders not resolved again");
            0
        }
    }
}

/// Create (no `id`) or update a category. Manager only.
pub fn do_menu_save_category(
    state: &AppState,
    input: SaveCategoryInput,
) -> Result<MenuSaved, String> {
    let user = access::operator(state, Access::Admin)?;
    let fiscal = fiscal_language(state)?;
    let names = clean_names(&input.names, &fiscal)?;
    let after = AdminCategory {
        id: input.id.unwrap_or(0),
        names,
        sort_order: clean_sort(input.sort_order)?,
        color: clean_color(input.color.as_deref())?,
        active: input.active,
    };
    let id = {
        let db = state.db.lock().map_err(errors::internal)?;
        let tx = write_tx(&db)?;
        let before = match input.id {
            Some(id) => Some(
                q::get_category(&tx, id)
                    .map_err(errors::internal)?
                    .ok_or_else(|| not_found("category", id))?,
            ),
            None => None,
        };
        let after = match &before {
            Some(b) => merge_on_base(q::CATEGORY, input.base.as_ref(), &after, b)?,
            None => after,
        };
        let id = commit(
            &tx,
            q::CATEGORY,
            SyncEntity::Category,
            before.as_ref(),
            &after,
            &user,
            |tx| q::write_category(tx, &after),
            input.id.unwrap_or(0),
            Base::of(input.base.as_ref()),
        )?;
        tx.commit().map_err(errors::internal)?;
        id
    };
    saved(state, id)
}

/// Create (no `id`) or update a product. Manager only.
pub fn do_menu_save_product(
    state: &AppState,
    input: SaveProductInput,
) -> Result<MenuSaved, String> {
    let user = access::operator(state, Access::Admin)?;
    let fiscal = fiscal_language(state)?;
    let names = clean_names(&input.names, &fiscal)?;
    // A weighed price comes from the scale, a free price from the operator.
    if input.open_price && input.sold_by_weight {
        return Err(invalid("sold_by_weight"));
    }
    let after = AdminProduct {
        id: input.id.unwrap_or(0),
        category_id: input.category_id,
        names,
        price_cents: clean_price("price_cents", input.price_cents)?,
        vat_code: clean_vat("vat_code", &input.vat_code)?,
        vat_code_takeaway: input
            .vat_code_takeaway
            .as_deref()
            .map(|c| clean_vat("vat_code_takeaway", c))
            .transpose()?,
        kitchen_printer: input.kitchen_printer,
        code: clean_code(input.code.as_deref())?,
        open_price: input.open_price,
        sold_by_weight: input.sold_by_weight,
        // Only a product sold by weight has a tare.
        scale_tare_grams: if input.sold_by_weight {
            clean_tare(input.scale_tare_grams)?
        } else {
            None
        },
        sort_order: clean_sort(input.sort_order)?,
        active: input.active,
    };
    let id = {
        let db = state.db.lock().map_err(errors::internal)?;
        let tx = write_tx(&db)?;
        if q::get_category(&tx, input.category_id)
            .map_err(errors::internal)?
            .is_none()
        {
            return Err(not_found("category", input.category_id));
        }
        let before = match input.id {
            Some(id) => Some(
                q::get_product(&tx, id)
                    .map_err(errors::internal)?
                    .ok_or_else(|| not_found("product", id))?,
            ),
            None => None,
        };
        let after = match &before {
            Some(b) => {
                let mut merged = merge_on_base(q::PRODUCT, input.base.as_ref(), &after, b)?;
                // The merged row keeps the rules the form's row was checked against.
                if merged.open_price && merged.sold_by_weight {
                    return Err(invalid("sold_by_weight"));
                }
                if !merged.sold_by_weight {
                    merged.scale_tare_grams = None;
                }
                if q::get_category(&tx, merged.category_id)
                    .map_err(errors::internal)?
                    .is_none()
                {
                    return Err(not_found("category", merged.category_id));
                }
                merged
            }
            None => after,
        };
        let id = commit(
            &tx,
            q::PRODUCT,
            SyncEntity::Item,
            before.as_ref(),
            &after,
            &user,
            |tx| q::write_product(tx, &after),
            input.id.unwrap_or(0),
            Base::of(input.base.as_ref()),
        )?;
        tx.commit().map_err(errors::internal)?;
        id
    };
    saved(state, id)
}

/// Create (no `id`) or update an option group of a product. Manager only. An existing group
/// stays on its product (`menu_parent_fixed`).
pub fn do_menu_save_modifier_group(
    state: &AppState,
    input: SaveModifierGroupInput,
) -> Result<MenuSaved, String> {
    let user = access::operator(state, Access::Admin)?;
    let fiscal = fiscal_language(state)?;
    let names = clean_names(&input.names, &fiscal)?;
    if input.min_select < 0 {
        return Err(invalid("min_select"));
    }
    if input.max_select < 1 {
        return Err(invalid("max_select"));
    }
    if input.min_select > input.max_select {
        return Err(invalid("min_select"));
    }
    let after = AdminGroup {
        id: input.id.unwrap_or(0),
        menu_item_id: input.menu_item_id,
        names,
        min_select: input.min_select,
        max_select: input.max_select,
        sort_order: clean_sort(input.sort_order)?,
        active: input.active,
    };
    let id = {
        let db = state.db.lock().map_err(errors::internal)?;
        let tx = write_tx(&db)?;
        if q::get_product(&tx, input.menu_item_id)
            .map_err(errors::internal)?
            .is_none()
        {
            return Err(not_found("product", input.menu_item_id));
        }
        let before = match input.id {
            Some(id) => Some(
                q::get_group(&tx, id)
                    .map_err(errors::internal)?
                    .ok_or_else(|| not_found("modifier_group", id))?,
            ),
            None => None,
        };
        if before
            .as_ref()
            .is_some_and(|b| b.menu_item_id != input.menu_item_id)
        {
            return Err(parent_fixed("modifier_group"));
        }
        let after = match &before {
            Some(b) => {
                let merged = merge_on_base(q::GROUP, input.base.as_ref(), &after, b)?;
                if merged.min_select > merged.max_select {
                    return Err(invalid("min_select"));
                }
                merged
            }
            None => after,
        };
        let id = commit(
            &tx,
            q::GROUP,
            SyncEntity::Group,
            before.as_ref(),
            &after,
            &user,
            |tx| q::write_group(tx, &after),
            input.id.unwrap_or(0),
            Base::of(input.base.as_ref()),
        )?;
        tx.commit().map_err(errors::internal)?;
        id
    };
    saved(state, id)
}

/// Create (no `id`) or update an option of a group. Manager only. An existing option stays in
/// its group (`menu_parent_fixed`).
pub fn do_menu_save_modifier(
    state: &AppState,
    input: SaveModifierInput,
) -> Result<MenuSaved, String> {
    let user = access::operator(state, Access::Admin)?;
    let fiscal = fiscal_language(state)?;
    let names = clean_names(&input.names, &fiscal)?;
    let after = AdminOption {
        id: input.id.unwrap_or(0),
        group_id: input.group_id,
        names,
        price_cents: clean_price("price_cents", input.price_cents)?,
        sort_order: clean_sort(input.sort_order)?,
        active: input.active,
    };
    let id = {
        let db = state.db.lock().map_err(errors::internal)?;
        let tx = write_tx(&db)?;
        if q::get_group(&tx, input.group_id)
            .map_err(errors::internal)?
            .is_none()
        {
            return Err(not_found("modifier_group", input.group_id));
        }
        let before = match input.id {
            Some(id) => Some(
                q::get_option(&tx, id)
                    .map_err(errors::internal)?
                    .ok_or_else(|| not_found("modifier", id))?,
            ),
            None => None,
        };
        if before
            .as_ref()
            .is_some_and(|b| b.group_id != input.group_id)
        {
            return Err(parent_fixed("modifier"));
        }
        let after = match &before {
            Some(b) => merge_on_base(q::OPTION, input.base.as_ref(), &after, b)?,
            None => after,
        };
        let id = commit(
            &tx,
            q::OPTION,
            SyncEntity::Option,
            before.as_ref(),
            &after,
            &user,
            |tx| q::write_option(tx, &after),
            input.id.unwrap_or(0),
            Base::of(input.base.as_ref()),
        )?;
        tx.commit().map_err(errors::internal)?;
        id
    };
    saved(state, id)
}

/// The fields whose value differs between two snapshots (every field of a creation).
fn changed_fields(before: Option<&str>, after: &str) -> Vec<String> {
    let after: serde_json::Value = serde_json::from_str(after).unwrap_or_default();
    let before: Option<serde_json::Value> = before.and_then(|b| serde_json::from_str(b).ok());
    let Some(fields) = after.as_object() else {
        return Vec::new();
    };
    fields
        .iter()
        .filter(|(k, _)| k.as_str() != "id")
        .filter(|(k, v)| {
            before
                .as_ref()
                .is_none_or(|b| b.get(k.as_str()) != Some(*v))
        })
        .map(|(k, _)| k.clone())
        .collect()
}

/// The name an entry had after a change.
fn label_of(after: &str, fiscal: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(after).unwrap_or_default();
    let names = value.get("names").and_then(|n| n.as_object());
    names
        .and_then(|n| {
            n.get(fiscal)
                .or_else(|| n.get("fr"))
                .or_else(|| n.values().next())
        })
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

fn present(db: &rusqlite::Connection, row: ChangeRow, fiscal: &str) -> MenuChange {
    let changed_by_name = pos_db::queries::users::get_user(db, &row.changed_by)
        .ok()
        .flatten()
        .map_or_else(|| row.changed_by.clone(), |u| u.name);
    MenuChange {
        label: label_of(&row.after_json, fiscal),
        changed_fields: changed_fields(row.before_json.as_deref(), &row.after_json),
        id: row.id,
        entity_type: row.entity_type,
        entity_id: row.entity_id,
        action: row.action,
        before_json: row.before_json,
        after_json: row.after_json,
        changed_by: row.changed_by,
        changed_by_name,
        changed_at: row.changed_at,
    }
}

/// The change log, newest first (at most `limit`, 1 to 500; 100 when none). Manager only.
pub fn do_list_menu_changes(
    state: &AppState,
    limit: Option<i64>,
) -> Result<Vec<MenuChange>, String> {
    access::operator(state, Access::Admin)?;
    let fiscal = fiscal_language(state)?;
    let db = state.db.lock().map_err(errors::internal)?;
    let rows =
        q::list_changes(&db, limit.unwrap_or(100).clamp(1, 500)).map_err(errors::internal)?;
    Ok(rows.into_iter().map(|r| present(&db, r, &fiscal)).collect())
}
