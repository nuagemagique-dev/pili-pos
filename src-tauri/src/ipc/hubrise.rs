use tauri::State;

use pos_engine::commands::hubrise::{
    OnlineOrdersStatus, PatchStatusRequest, SetConfirmedTimeRequest, WebshopOrderSummary,
};

use super::Managed;

#[tauri::command(async)]
pub fn hubrise_list_webshop_orders(
    state: State<'_, Managed>,
) -> Result<Vec<WebshopOrderSummary>, String> {
    pos_engine::commands::hubrise::do_list_webshop_orders(state.inner())
}

#[tauri::command]
pub async fn hubrise_patch_order_status(
    state: State<'_, Managed>,
    req: PatchStatusRequest,
) -> Result<(), String> {
    pos_engine::commands::hubrise::do_patch_order_status(
        state.inner(),
        &req.hubrise_order_id,
        &req.new_status,
    )
}

/// Queue a new `confirmed_time` for HubRise and show it at once.
#[tauri::command]
pub async fn hubrise_set_confirmed_time(
    state: State<'_, Managed>,
    req: SetConfirmedTimeRequest,
) -> Result<(), String> {
    pos_engine::commands::hubrise::do_set_confirmed_time(
        state.inner(),
        &req.hubrise_order_id,
        &req.confirmed_time,
    )
}

/// The online orders link: pili-api health, queue, failed and late orders.
#[tauri::command(async)]
pub fn online_orders_status(state: State<'_, Managed>) -> Result<OnlineOrdersStatus, String> {
    pos_engine::commands::hubrise::do_online_orders_status(state.inner())
}

/// Pull the online orders from pili-api now.
#[tauri::command]
pub async fn pull_online_orders(state: State<'_, Managed>) -> Result<usize, String> {
    pos_engine::commands::hubrise::do_pull_online_orders(state.inner()).await
}

/// Send the menu to pili-api (the manual "Exporter le catalogue" button).
#[tauri::command]
pub async fn export_catalog(
    state: State<'_, Managed>,
) -> Result<pos_engine::commands::hubrise::CatalogExportOutcome, String> {
    pos_engine::commands::hubrise::do_export_catalog(state.inner()).await
}

/// Sync the menu with pili-api now (the "Synchroniser le menu" button).
#[tauri::command]
pub async fn sync_catalog_now(
    state: State<'_, Managed>,
) -> Result<pos_engine::commands::menu_sync::CatalogSyncOutcome, String> {
    pos_engine::commands::menu_sync::do_sync_catalog_now(state.inner()).await
}

/// The menu sync panel: pending changes, last sync, error, refused changes.
#[tauri::command(async)]
pub fn catalog_sync_status(
    state: State<'_, Managed>,
) -> Result<pos_engine::commands::menu_sync::CatalogSyncStatus, String> {
    pos_engine::commands::menu_sync::do_catalog_sync_status(state.inner())
}

/// How each HubRise channel is signed (Settings).
#[tauri::command(async)]
pub fn hubrise_list_channels(
    state: State<'_, Managed>,
) -> Result<Vec<pos_hubrise::webshop::Channel>, String> {
    pos_engine::commands::hubrise::do_list_channels(state.inner())
}

/// Add or change a channel; pending orders resolve again. Returns how
/// many of them now resolve cleanly.
#[tauri::command(async)]
pub fn hubrise_set_channel(
    state: State<'_, Managed>,
    channel: pos_hubrise::webshop::Channel,
) -> Result<usize, String> {
    pos_engine::commands::hubrise::do_set_channel(state.inner(), &channel)
}
