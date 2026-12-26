//! The network devices facade (engine module `network_devices`): three commands as async methods of
//! [`PosEngine`].
//!
//! Each method mirrors its Tauri wrapper (`src-tauri/src/ipc/network_devices.rs`): the same
//! parameter names and the single engine call. Addresses only, never fiscal.

use pos_engine::commands::network_devices;

use crate::convert;
use crate::core::PosEngine;
use crate::error::PosError;
use crate::records::network_devices::NetworkDevice;

#[uniffi::export]
impl PosEngine {
    /// The FDM, printers, card terminal and scale with their addresses, and what the search found
    /// for the lost ones. No login needed.
    #[expect(
        clippy::redundant_closure,
        reason = "check_command_parity.py wants the engine call spelled out"
    )]
    pub async fn get_network_devices(&self) -> Result<Vec<NetworkDevice>, PosError> {
        let devices = self
            .blocking(|st| network_devices::do_get_network_devices(st))
            .await?;
        convert::out(&devices)
    }

    /// Use the device found at `address` for `role`.
    pub async fn use_network_device(
        &self,
        role: String,
        address: String,
    ) -> Result<Vec<NetworkDevice>, PosError> {
        let devices = self
            .spawn(move |st| async move {
                network_devices::do_use_network_device(&st, role, address).await
            })
            .await?;
        convert::out(&devices)
    }

    /// Look for the lost devices again soon (within 30 s).
    #[expect(
        clippy::redundant_closure,
        reason = "check_command_parity.py wants the engine call spelled out"
    )]
    pub async fn search_network_devices(&self) -> Result<(), PosError> {
        self.blocking(|st| network_devices::do_search_network_devices(st))
            .await
    }
}
