//! The open day facade (engine module `open_day`): one read-only command as an async
//! method of [`PosEngine`], mirroring `src-tauri/src/ipc/open_day.rs`. Managers only.

use pos_engine::commands::open_day;

use crate::convert;
use crate::core::PosEngine;
use crate::error::PosError;
use crate::records::open_day::OpenDay;

#[uniffi::export]
impl PosEngine {
    /// The open booking period before its Z, unsigned; managers only.
    #[expect(
        clippy::redundant_closure,
        reason = "check_command_parity.py wants the engine call spelled out"
    )]
    pub async fn get_open_day(&self) -> Result<OpenDay, PosError> {
        let day = self.blocking(|st| open_day::do_get_open_day(st)).await?;
        convert::out(&day)
    }
}
