use tauri::State;

use pos_engine::commands::signing::SignRequestClosure;

use super::Managed;

/// Close the open sign request the FDM keeps refusing (manager, PIN):
/// the request is sent once more first; see the engine command.
#[tauri::command]
pub async fn close_refused_sign_request(
    state: State<'_, Managed>,
    insz: String,
    pin: String,
) -> Result<SignRequestClosure, String> {
    pos_engine::commands::signing::do_close_refused_sign_request(state.inner(), insz, pin).await
}
