//! The bar / kitchen printers facade (engine module `slip_printers`): six commands as async methods
//! of [`PosEngine`].
//!
//! Each method mirrors its Tauri wrapper (`src-tauri/src/ipc/slip_printers.rs`): the same parameter
//! names and the single engine call. Local data, never fiscal. Any logged-in operator reads the
//! list and prints a failed slip again; the setting is for managers.

use pos_engine::commands::slip_printers;

use crate::convert;
use crate::core::PosEngine;
use crate::error::PosError;
use crate::records::common::SlipOutcome;
use crate::records::slip_printers::{FailedSlip, SlipPrinterStatus, SlipPrinters};

#[uniffi::export]
impl PosEngine {
    /// The bar / kitchen printers and what each one prints.
    #[expect(
        clippy::redundant_closure,
        reason = "check_command_parity.py wants the engine call spelled out"
    )]
    pub async fn get_slip_printers(&self) -> Result<SlipPrinters, PosError> {
        let list = self
            .blocking(|st| slip_printers::do_get_slip_printers(st))
            .await?;
        convert::out(&list)
    }

    /// Store the bar / kitchen printers; managers only.
    pub async fn set_slip_printers(&self, input: SlipPrinters) -> Result<SlipPrinters, PosError> {
        let input: slip_printers::SlipPrinters = convert::inp(&input)?;
        let stored = self
            .blocking(move |st| slip_printers::do_set_slip_printers(st, input))
            .await?;
        convert::out(&stored)
    }

    /// Whether each printer of the list answers.
    pub async fn check_slip_printers(&self) -> Result<Vec<SlipPrinterStatus>, PosError> {
        let states = self
            .spawn(|st| async move { slip_printers::do_check_slip_printers(&st).await })
            .await?;
        convert::out(&states)
    }

    /// The slips that did not come out, oldest first.
    #[expect(
        clippy::redundant_closure,
        reason = "check_command_parity.py wants the engine call spelled out"
    )]
    pub async fn list_failed_slips(&self) -> Result<Vec<FailedSlip>, PosError> {
        let slips = self
            .blocking(|st| slip_printers::do_list_failed_slips(st))
            .await?;
        convert::out(&slips)
    }

    /// Print a failed slip again, headed as a reprint.
    pub async fn reprint_failed_slip(&self, id: i64) -> Result<SlipOutcome, PosError> {
        let outcome = self
            .spawn(move |st| async move { slip_printers::do_reprint_failed_slip(&st, id).await })
            .await?;
        convert::out(&outcome)
    }

    /// Take a failed slip off the list without printing it.
    pub async fn dismiss_failed_slip(&self, id: i64) -> Result<(), PosError> {
        self.blocking(move |st| slip_printers::do_dismiss_failed_slip(st, id))
            .await
    }
}
