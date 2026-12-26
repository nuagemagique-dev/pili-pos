//! ESC/POS printing: tickets, reports and cash drawer, in CP858, with
//! Chinese on the bar / kitchen slips that ask for it.

pub mod allergen_sheet;
pub mod bar_ticket;
pub mod customer_slip;
pub mod drawer;
pub mod epos;
pub mod escpos;
pub mod gift_voucher;
pub mod invoice;
pub mod kitchen_ticket;
mod labels;
pub mod lane;
#[cfg(test)]
mod papers;
pub mod receipt;
pub mod render;
pub mod report;
pub mod sales_report;
pub mod slip_text;
pub mod transport;
