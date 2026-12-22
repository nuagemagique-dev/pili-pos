//! Facade of the reports, shifts, financial and settings commands (engine modules `report`,
//! `social`, `financial`, `settings`, `fdm_monitor`, `signing`): one method per Tauri command, same
//! parameter names, one engine call each.

use crate::convert;
use crate::core::PosEngine;
use crate::error::PosError;
use crate::records::common::{FdmHealth, PaymentMethod};
use crate::records::reports::{
    FinancialResult, MoneyDirection, OpenShift, PosSettings, ReportResult, SalePayments,
    SalesReport, SignRequestClosure, SocialResult, ZReportSummary,
};

// The closures name the engine function at the call, which `check_command_parity.py` looks for.
#[expect(
    clippy::redundant_closure,
    reason = "check_command_parity.py wants the engine call spelled out"
)]
#[uniffi::export]
impl PosEngine {
    /// Generate an X-report (mid-day, non-resetting).
    pub async fn generate_x_report(&self, employee_insz: String) -> Result<ReportResult, PosError> {
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::report::do_generate_x_report(&engine, employee_insz).await
            })
            .await?;
        convert::out(&result)
    }

    /// Generate the end-of-day Z (financial Z and user Z, signed together).
    pub async fn generate_z_report(&self, employee_insz: String) -> Result<ReportResult, PosError> {
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::report::do_generate_z_report(&engine, employee_insz).await
            })
            .await?;
        convert::out(&result)
    }

    /// Generate a user X-report (non-resetting) on demand.
    pub async fn generate_user_x_report(
        &self,
        employee_insz: String,
    ) -> Result<ReportResult, PosError> {
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::report::do_generate_user_x_report(&engine, employee_insz)
                    .await
            })
            .await?;
        convert::out(&result)
    }

    /// Whether the end-of-day Z is due (no Z today and past the reminder hour).
    pub async fn needs_z_report(&self) -> Result<bool, PosError> {
        self.blocking(|state| pos_engine::commands::report::do_needs_z_report(state))
            .await
    }

    /// Past Z-reports for the history view, newest first.
    pub async fn list_z_reports(&self) -> Result<Vec<ZReportSummary>, PosError> {
        let rows = self
            .blocking(|state| pos_engine::commands::report::do_list_z_reports(state))
            .await?;
        convert::out(&rows)
    }

    /// Create a timestamped backup of the live database; returns the backup path.
    pub async fn backup_database(&self) -> Result<String, PosError> {
        self.blocking(|state| pos_engine::commands::report::do_backup_database(state))
            .await
    }

    /// The non-fiscal sales report of the booking dates `from_date..=to_date` (`YYYY-MM-DD`, at
    /// most 92 days). Manager.
    pub async fn sales_report(
        &self,
        from_date: String,
        to_date: String,
    ) -> Result<SalesReport, PosError> {
        let report = self
            .blocking(move |state| {
                pos_engine::commands::sales_report::do_sales_report(state, from_date, to_date)
            })
            .await?;
        convert::out(&report)
    }

    /// Print the non-fiscal sales report of the range on the ticket printer. Manager.
    pub async fn print_sales_report(
        &self,
        from_date: String,
        to_date: String,
    ) -> Result<(), PosError> {
        self.spawn(move |engine| async move {
            pos_engine::commands::sales_report::do_print_sales_report(&engine, from_date, to_date)
                .await
        })
        .await
    }

    /// Register an employee clock-in (ONSS presence start).
    pub async fn work_in(&self, employee_insz: String) -> Result<SocialResult, PosError> {
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::social::do_work_in(&engine, employee_insz).await
            })
            .await?;
        convert::out(&result)
    }

    /// Register an employee clock-out (ONSS presence end).
    pub async fn work_out(&self, employee_insz: String) -> Result<SocialResult, PosError> {
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::social::do_work_out(&engine, employee_insz).await
            })
            .await?;
        convert::out(&result)
    }

    /// A manager registers another employee's arrival (S event of the
    /// employee, the manager kept for the audit).
    pub async fn clock_in_employee(&self, employee_insz: String) -> Result<SocialResult, PosError> {
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::social::do_clock_in_employee(&engine, employee_insz).await
            })
            .await?;
        convert::out(&result)
    }

    /// A manager registers another employee's departure.
    pub async fn clock_out_employee(
        &self,
        employee_insz: String,
    ) -> Result<SocialResult, PosError> {
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::social::do_clock_out_employee(&engine, employee_insz).await
            })
            .await?;
        convert::out(&result)
    }

    /// End the employee's shift: PIN check, clock-out, session closed.
    pub async fn end_shift(
        &self,
        insz: String,
        pin: Option<String>,
    ) -> Result<SocialResult, PosError> {
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::social::do_end_shift(&engine, insz, pin).await
            })
            .await?;
        convert::out(&result)
    }

    /// Employees currently on shift.
    pub async fn list_open_shifts(&self) -> Result<Vec<OpenShift>, PosError> {
        let rows = self
            .blocking(|state| pos_engine::commands::social::do_list_open_shifts(state))
            .await?;
        convert::out(&rows)
    }

    /// Record a cash movement (money in, money out) or the count of the drawer.
    /// `open_drawer` also opens the drawer once after the movement is signed.
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "UniFFI export: the argument is part of the Kotlin API"
    )]
    pub async fn money_in_out(
        &self,
        employee_insz: String,
        amount_cents: i64,
        direction: MoneyDirection,
        reason: String,
        open_drawer: bool,
    ) -> Result<FinancialResult, PosError> {
        let direction: pos_engine::commands::financial::MoneyDirection = convert::inp(&direction)?;
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::financial::do_money_in_out(
                    &engine,
                    employee_insz,
                    amount_cents,
                    direction,
                    reason,
                    open_drawer.into(),
                )
                .await
            })
            .await?;
        convert::out(&result)
    }

    /// The payment lines of a signed sale and whether one can be corrected (managers only).
    pub async fn list_sale_payments(&self, fiscal_event_id: i64) -> Result<SalePayments, PosError> {
        let payments = self
            .blocking(move |state| {
                pos_engine::commands::payment_correction::do_list_sale_payments(
                    state,
                    fiscal_event_id,
                )
            })
            .await?;
        convert::out(&payments)
    }

    /// Correct the method of one payment line of a sale signed today (event F), confirmed by the
    /// manager's PIN (no PIN: the staff switch option stands in for it, else `pin_required`).
    pub async fn correct_payment(
        &self,
        fiscal_event_id: i64,
        line_index: i32,
        method: PaymentMethod,
        insz: String,
        pin: Option<String>,
    ) -> Result<FinancialResult, PosError> {
        let method: pos_fiscal::payment::PaymentMethod = convert::inp(&method)?;
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::payment_correction::do_correct_payment(
                    &engine,
                    fiscal_event_id,
                    line_index,
                    method,
                    insz,
                    pin,
                )
                .await
            })
            .await?;
        convert::out(&result)
    }

    /// Record a fiscal drawer opening outside of a sale.
    pub async fn open_drawer_fiscal(
        &self,
        employee_insz: String,
    ) -> Result<FinancialResult, PosError> {
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::financial::do_open_drawer_fiscal(&engine, employee_insz).await
            })
            .await?;
        convert::out(&result)
    }

    /// The settings the screens show, with the software version of this build.
    pub async fn get_settings(&self) -> Result<PosSettings, PosError> {
        let settings = self
            .blocking(|state| pos_engine::commands::settings::do_get_settings(state))
            .await?;
        convert::out(&settings)
    }

    /// Switch the training mode; returns the new value. Turning it on needs the manager's PIN.
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "UniFFI export: the argument is part of the Kotlin API"
    )]
    pub async fn set_training_mode(
        &self,
        enabled: bool,
        operator_pin: Option<String>,
    ) -> Result<bool, PosError> {
        self.blocking(move |state| {
            pos_engine::commands::settings::do_set_training_mode(state, enabled, operator_pin)
        })
        .await
    }

    /// The last FDM health the monitor knows (`None` before the first check).
    pub async fn fdm_health(&self) -> Result<Option<FdmHealth>, PosError> {
        let health = self
            .blocking(|state| pos_engine::commands::fdm_monitor::do_fdm_health(state))
            .await?;
        convert::out(&health)
    }

    /// Check the FDM now; the health is stored and emitted as an `FdmStatus` event.
    pub async fn fdm_check_now(&self) -> Result<FdmHealth, PosError> {
        let health = self
            .spawn(|engine| async move {
                pos_engine::commands::fdm_monitor::do_fdm_check_now(&engine).await
            })
            .await?;
        convert::out(&health)
    }

    /// Close the open sign request the FDM keeps refusing, so that signing can go on (the manager
    /// `insz` with their PIN). The request is first sent once more, unchanged; it is closed (its
    /// ticket number never used) only when that resend got the same well-formed refusal as the
    /// answers before it, three in a row. A lost or unreadable answer is never closable this way
    /// (`sign_request_not_closable`, with `refusals` and `needed`).
    pub async fn close_refused_sign_request(
        &self,
        insz: String,
        pin: String,
    ) -> Result<SignRequestClosure, PosError> {
        let closure = self
            .spawn(move |engine| async move {
                pos_engine::commands::signing::do_close_refused_sign_request(&engine, insz, pin)
                    .await
            })
            .await?;
        convert::out(&closure)
    }
}
