//! The staff switch facade (engine module `staff_switch`): the option "one tap once clocked in"
//! and the hand-over of the session, as async methods of [`PosEngine`].
//!
//! Each method mirrors its Tauri wrapper (`src-tauri/src/ipc/staff_switch.rs`): the same parameter
//! names and the single engine call.

use pos_engine::commands::staff_switch;

use crate::convert;
use crate::core::PosEngine;
use crate::error::PosError;
use crate::records::auth::User;
use crate::records::staff_switch::StaffSwitch;

#[uniffi::export]
impl PosEngine {
    /// The option, and whose name alone opens their session now. No session needed.
    #[expect(
        clippy::redundant_closure,
        reason = "check_command_parity.py wants the engine call spelled out"
    )]
    pub async fn get_staff_switch(&self) -> Result<StaffSwitch, PosError> {
        let value = self
            .blocking(|st| staff_switch::do_get_staff_switch(st))
            .await?;
        convert::out(&value)
    }

    /// Switch the option on or off; managers only.
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "UniFFI export: the argument is part of the Kotlin API"
    )]
    pub async fn set_staff_switch(&self, enabled: bool) -> Result<StaffSwitch, PosError> {
        let value = self
            .blocking(move |st| staff_switch::do_set_staff_switch(st, enabled))
            .await?;
        convert::out(&value)
    }

    /// Hand the open session over to `insz`, on shift, without their PIN. The order on screen is
    /// registered first in the name of the one who leaves; refused during a card payment
    /// (`staff_switch_payment`) and for someone who must type their PIN (`pin_required`).
    pub async fn switch_user(&self, insz: String) -> Result<User, PosError> {
        let user = self
            .spawn(move |engine| async move {
                pos_engine::commands::staff_switch::do_switch_user(&engine, insz).await
            })
            .await?;
        convert::out(&user)
    }
}
