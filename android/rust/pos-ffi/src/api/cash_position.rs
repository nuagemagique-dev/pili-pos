//! The cash position facade (engine module `cash_position`): one read-only command as an async
//! method of [`PosEngine`], mirroring `src-tauri/src/ipc/cash_position.rs`. Managers only.

use pos_engine::commands::cash_position;

use crate::convert;
use crate::core::PosEngine;
use crate::error::PosError;
use crate::records::cash_position::CashPosition;

#[uniffi::export]
impl PosEngine {
    /// The last drawer count and what should be in the drawer now; managers only.
    #[expect(
        clippy::redundant_closure,
        reason = "check_command_parity.py wants the engine call spelled out"
    )]
    pub async fn get_cash_position(&self) -> Result<CashPosition, PosError> {
        let position = self
            .blocking(|st| cash_position::do_get_cash_position(st))
            .await?;
        convert::out(&position)
    }
}
