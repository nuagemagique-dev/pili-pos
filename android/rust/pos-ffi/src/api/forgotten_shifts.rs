//! The forgotten shifts facade (engine module `forgotten_shifts`): async methods of
//! [`PosEngine`], mirroring `src-tauri/src/ipc/forgotten_shifts.rs`.

use pos_engine::commands::forgotten_shifts;

use crate::convert;
use crate::core::PosEngine;
use crate::error::PosError;
use crate::records::forgotten_shifts::ForgottenShift;
use crate::records::reports::SocialResult;

#[uniffi::export]
impl PosEngine {
    /// The shift the person logged in forgot to end on an earlier day.
    #[expect(
        clippy::redundant_closure,
        reason = "check_command_parity.py wants the engine call spelled out"
    )]
    pub async fn get_forgotten_shift(&self) -> Result<Option<ForgottenShift>, PosError> {
        let shift = self
            .blocking(|st| forgotten_shifts::do_get_forgotten_shift(st))
            .await?;
        convert::out(&shift)
    }

    /// End that shift and start the one of today; `left_at` ("HH:MM") is kept for the payroll,
    /// never signed.
    pub async fn close_forgotten_shift(&self, left_at: String) -> Result<SocialResult, PosError> {
        let result = self
            .spawn(move |engine| async move {
                forgotten_shifts::do_close_forgotten_shift(&engine, left_at).await
            })
            .await?;
        convert::out(&result)
    }

    /// The shifts that ran over the end of their day; managers only.
    #[expect(
        clippy::redundant_closure,
        reason = "check_command_parity.py wants the engine call spelled out"
    )]
    pub async fn list_forgotten_shifts(&self) -> Result<Vec<ForgottenShift>, PosError> {
        let shifts = self
            .blocking(|st| forgotten_shifts::do_list_forgotten_shifts(st))
            .await?;
        convert::out(&shifts)
    }

    /// A manager gives or corrects the hour of one of them.
    pub async fn set_shift_left_at(
        &self,
        shift_id: i64,
        left_at: String,
    ) -> Result<Vec<ForgottenShift>, PosError> {
        let shifts = self
            .blocking(move |st| forgotten_shifts::do_set_shift_left_at(st, shift_id, &left_at))
            .await?;
        convert::out(&shifts)
    }
}
