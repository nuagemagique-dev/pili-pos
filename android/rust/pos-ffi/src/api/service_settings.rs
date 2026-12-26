//! The service settings facade (engine module `service_settings`): two commands as async methods of
//! [`PosEngine`], mirroring `src-tauri/src/ipc/service_settings.rs`. Local data, never fiscal. Any
//! logged-in operator reads them; the setting is for managers.

use pos_engine::commands::service_settings;

use crate::convert;
use crate::core::PosEngine;
use crate::error::PosError;
use crate::records::service_settings::ServiceSettings;

#[uniffi::export]
impl PosEngine {
    /// The service settings.
    #[expect(
        clippy::redundant_closure,
        reason = "check_command_parity.py wants the engine call spelled out"
    )]
    pub async fn get_service_settings(&self) -> Result<ServiceSettings, PosError> {
        let settings = self
            .blocking(|st| service_settings::do_get_service_settings(st))
            .await?;
        convert::out(&settings)
    }

    /// Store the service settings; managers only.
    pub async fn set_service_settings(
        &self,
        input: ServiceSettings,
    ) -> Result<ServiceSettings, PosError> {
        let input: service_settings::ServiceSettings = convert::inp(&input)?;
        let stored = self
            .blocking(move |st| service_settings::do_set_service_settings(st, input))
            .await?;
        convert::out(&stored)
    }
}
