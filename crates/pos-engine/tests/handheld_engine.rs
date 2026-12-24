//! The commands of the waiter handhelds against a real engine on disk and the
//! mock FDM: sends, provisional bills, card payments with a crash at each
//! step, roles, and the till left alone.

#![cfg(feature = "handheld")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

#[path = "handheld_engine/admin.rs"]
mod admin;
#[path = "handheld_engine/crashes.rs"]
mod crashes;
#[path = "handheld_engine/orders.rs"]
mod orders;
#[path = "handheld_engine/payments.rs"]
mod payments;
#[path = "handheld_engine/races.rs"]
mod races;
#[path = "handheld_engine/support.rs"]
mod support;
#[path = "handheld_engine/till.rs"]
mod till;
