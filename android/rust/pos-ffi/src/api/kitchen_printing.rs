//! The kitchen printing switch facade (engine module `kitchen_printing`): two commands as async
//! methods of [`PosEngine`].
//!
//! Each method mirrors its Tauri wrapper (`src-tauri/src/ipc/kitchen_printing.rs`): the same
//! parameter names and the single engine call. Local data, never fiscal. Any logged-in operator
//! reads the switch; changing it is for managers.

use pos_engine::commands::kitchen_printing;

use crate::core::PosEngine;
use crate::error::PosError;

#[uniffi::export]
impl PosEngine {
    /// Whether bar and kitchen slips are printed (on by default).
    #[expect(
        clippy::redundant_closure,
        reason = "check_command_parity.py wants the engine call spelled out"
    )]
    pub async fn get_kitchen_printing(&self) -> Result<bool, PosError> {
        self.blocking(|st| kitchen_printing::do_get_kitchen_printing(st))
            .await
    }

    /// Switch the kitchen printing on or off; managers only. Returns the value stored.
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "UniFFI export: the argument is part of the Kotlin API"
    )]
    pub async fn set_kitchen_printing(&self, enabled: bool) -> Result<bool, PosError> {
        self.blocking(move |st| kitchen_printing::do_set_kitchen_printing(st, enabled))
            .await
    }
}
