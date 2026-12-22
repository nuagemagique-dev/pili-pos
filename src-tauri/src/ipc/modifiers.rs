use pos_core::order::OrderLine;
use pos_db::queries::menu::ModifierGroup;
use tauri::State;

use pos_engine::commands::modifiers::AddWithModifiersInput;

use super::Managed;

#[tauri::command(async)]
pub fn get_item_modifiers(
    state: State<'_, Managed>,
    menu_item_id: i64,
    lang: Option<String>,
) -> Result<Vec<ModifierGroup>, String> {
    pos_engine::commands::modifiers::do_get_item_modifiers_localized(
        state.inner(),
        menu_item_id,
        lang.as_deref(),
    )
}

#[tauri::command(async)]
pub fn add_order_line_with_modifiers(
    state: State<'_, Managed>,
    input: AddWithModifiersInput,
) -> Result<OrderLine, String> {
    pos_engine::commands::modifiers::do_add_order_line_with_modifiers(state.inner(), &input)
}

#[tauri::command(async)]
pub fn change_line_modifiers(
    state: State<'_, Managed>,
    line_id: i64,
    modifier_ids: Vec<i64>,
) -> Result<OrderLine, String> {
    pos_engine::commands::modifiers::do_change_line_modifiers(state.inner(), line_id, &modifier_ids)
}
