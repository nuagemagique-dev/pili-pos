//! Records of the bar / kitchen printers (engine module `slip_printers`): the list, its routes, the
//! state of each printer and the slips that did not come out. Mirror the engine types (PD56): same
//! field names, same serde form, `deny_unknown_fields`.

/// `pos_core::config::SlipLanguage`: what a printer's slips are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum SlipLanguage {
    Ticket,
    Chinese,
    Both,
}

/// `pos_engine::commands::slip_printers::SlipPrinter`: one bar / kitchen printer.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SlipPrinter {
    /// Unique in the list; the routes name it.
    pub id: i64,
    pub name: String,
    /// `host` or `host:port`.
    pub address: String,
    /// 80 or 58.
    pub paper_mm: i32,
    pub language: SlipLanguage,
}

/// `pos_engine::commands::slip_printers::SlipRoute`: a category or a product and its printer.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SlipRoute {
    /// The category or menu item id.
    pub id: i64,
    pub printer_id: i64,
}

/// `pos_engine::commands::slip_printers::SlipPrinters`: an empty list keeps the single printer of
/// `pos.json`; the first printer takes what no route names.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SlipPrinters {
    pub printers: Vec<SlipPrinter>,
    pub categories: Vec<SlipRoute>,
    /// Products that do not follow their category.
    pub products: Vec<SlipRoute>,
}

/// `pos_engine::commands::slip_printers::SlipPrinterStatus`: whether a printer answers.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SlipPrinterStatus {
    pub id: i64,
    pub name: String,
    pub connected: bool,
}

/// `pos_engine::commands::slip_printers::FailedSlip`: a slip that did not come out.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FailedSlip {
    pub id: i64,
    /// Empty when the installation has a single slip printer.
    pub printer_name: String,
    /// The table ("A-19") or the takeaway number ("E-61").
    pub label: String,
    /// "12:09".
    pub time: String,
}
