//! The menu editor records (V11-D17): the FFI mirror of `pos_engine::commands::menu_admin`
//! and of the rows of `pos_db::queries::menu_admin`. Names per language are a map of language
//! code to name (the engine's ordered map is a `HashMap` here: `UniFFI` has no ordered map; the
//! serde form is the same JSON object).

use std::collections::HashMap;

/// `pos_db::queries::menu_admin::AdminCategory`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct AdminCategory {
    pub id: i64,
    pub names: HashMap<String, String>,
    pub sort_order: i32,
    pub color: Option<String>,
    pub active: bool,
}

/// `pos_db::queries::menu_admin::AdminProduct`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the engine's plain product flags over the FFI"
)]
pub struct AdminProduct {
    pub id: i64,
    pub category_id: i64,
    pub names: HashMap<String, String>,
    pub price_cents: i64,
    pub vat_code: String,
    pub vat_code_takeaway: Option<String>,
    pub kitchen_printer: bool,
    pub code: Option<String>,
    pub open_price: bool,
    /// `price_cents` is then the price per kilo; the line comes from the scale.
    #[uniffi(default = false)]
    pub sold_by_weight: bool,
    /// Weight of the empty container, sent to the scale with the price.
    #[uniffi(default = None)]
    pub scale_tare_grams: Option<i64>,
    pub sort_order: i32,
    pub active: bool,
}

/// `pos_db::queries::menu_admin::AdminGroup`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct AdminGroup {
    pub id: i64,
    pub menu_item_id: i64,
    pub names: HashMap<String, String>,
    pub min_select: i32,
    pub max_select: i32,
    pub sort_order: i32,
    pub active: bool,
}

/// `pos_db::queries::menu_admin::AdminOption`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct AdminOption {
    pub id: i64,
    pub group_id: i64,
    pub names: HashMap<String, String>,
    pub price_cents: i64,
    pub sort_order: i32,
    pub active: bool,
}

/// `pos_engine::commands::menu_admin::MenuAdmin`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct MenuAdmin {
    pub languages: Vec<String>,
    pub categories: Vec<AdminCategory>,
    pub products: Vec<AdminProduct>,
    pub groups: Vec<AdminGroup>,
    pub options: Vec<AdminOption>,
    pub allergens: Vec<AdminAllergens>,
}

/// `pos_engine::commands::menu_admin::AdminAllergens`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct AdminAllergens {
    pub entity_type: String,
    pub entity_id: i64,
    pub contains: Vec<String>,
    pub may_contain: Vec<String>,
}

/// `pos_engine::commands::menu_admin::MenuSaved`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct MenuSaved {
    pub id: i64,
    pub menu: MenuAdmin,
}

/// `pos_engine::commands::menu_admin::MenuChange`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct MenuChange {
    pub id: i64,
    pub entity_type: String,
    pub entity_id: i64,
    pub action: String,
    pub label: String,
    pub changed_fields: Vec<String>,
    pub before_json: Option<String>,
    pub after_json: String,
    pub changed_by: String,
    pub changed_by_name: String,
    pub changed_at: String,
}

/// `pos_engine::commands::menu_admin::SaveCategoryInput`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct SaveCategoryInput {
    pub id: Option<i64>,
    pub names: HashMap<String, String>,
    pub sort_order: i32,
    pub color: Option<String>,
    pub active: bool,
    /// The entry as the form loaded it (catalog sync step 3): only the fields changed from it are
    /// written, and a field changed meanwhile elsewhere is refused (`menu_changed_meanwhile`).
    /// `None` (an older client): the form is written whole.
    #[uniffi(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<AdminCategory>,
}

/// `pos_engine::commands::menu_admin::SaveProductInput`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the engine's plain product flags over the FFI"
)]
pub struct SaveProductInput {
    pub id: Option<i64>,
    pub category_id: i64,
    pub names: HashMap<String, String>,
    pub price_cents: i64,
    pub vat_code: String,
    pub vat_code_takeaway: Option<String>,
    pub kitchen_printer: bool,
    pub code: Option<String>,
    pub open_price: bool,
    /// `price_cents` is then the price per kilo; the line comes from the scale.
    #[uniffi(default = false)]
    pub sold_by_weight: bool,
    /// Weight of the empty container, sent to the scale with the price.
    #[uniffi(default = None)]
    pub scale_tare_grams: Option<i64>,
    pub sort_order: i32,
    pub active: bool,
    /// The entry as the form loaded it (catalog sync step 3): only the fields changed from it are
    /// written, and a field changed meanwhile elsewhere is refused (`menu_changed_meanwhile`).
    /// `None` (an older client): the form is written whole.
    #[uniffi(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<AdminProduct>,
}

/// `pos_engine::commands::menu_admin::SaveModifierGroupInput`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct SaveModifierGroupInput {
    pub id: Option<i64>,
    pub menu_item_id: i64,
    pub names: HashMap<String, String>,
    pub min_select: i32,
    pub max_select: i32,
    pub sort_order: i32,
    pub active: bool,
    /// The entry as the form loaded it (catalog sync step 3): only the fields changed from it are
    /// written, and a field changed meanwhile elsewhere is refused (`menu_changed_meanwhile`).
    /// `None` (an older client): the form is written whole.
    #[uniffi(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<AdminGroup>,
}

/// `pos_engine::commands::menu_admin::SaveModifierInput`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct SaveModifierInput {
    pub id: Option<i64>,
    pub group_id: i64,
    pub names: HashMap<String, String>,
    pub price_cents: i64,
    pub sort_order: i32,
    pub active: bool,
    /// The entry as the form loaded it (catalog sync step 3): only the fields changed from it are
    /// written, and a field changed meanwhile elsewhere is refused (`menu_changed_meanwhile`).
    /// `None` (an older client): the form is written whole.
    #[uniffi(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<AdminOption>,
}
