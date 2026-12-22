use pos_core::user::User;
use pos_engine::commands::staff_switch::StaffSwitch;
use tauri::State;

use super::Managed;

/// Whether staff switch with one tap once clocked in, and who can now.
/// No session needed (login screen).
#[tauri::command(async)]
pub fn get_staff_switch(state: State<'_, Managed>) -> Result<StaffSwitch, String> {
    pos_engine::commands::staff_switch::do_get_staff_switch(state.inner())
}

/// Switch the option on or off; managers only.
#[tauri::command(async)]
pub fn set_staff_switch(state: State<'_, Managed>, enabled: bool) -> Result<StaffSwitch, String> {
    pos_engine::commands::staff_switch::do_set_staff_switch(state.inner(), enabled)
}

/// Hand the open session over to `insz`, on shift, without their PIN.
#[tauri::command]
pub async fn switch_user(state: State<'_, Managed>, insz: String) -> Result<User, String> {
    pos_engine::commands::staff_switch::do_switch_user(state.inner(), insz).await
}
