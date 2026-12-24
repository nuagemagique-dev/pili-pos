//! The client against the real server, engine and database of the till, a
//! mock FDM and the simulated payment app, through a proxy that loses,
//! repeats and delays (plan, WP5).
//!
//! Every scenario ends with [`rig::Rig::check`]: at most one launch of the
//! payment app per payment, one sale, one ticket.
#![expect(
    clippy::unwrap_used,
    clippy::assert_is_empty,
    reason = "a panic is the assertion of a test"
)]

#[path = "../support/device.rs"]
mod device;
mod link;
mod orders;
mod payments;
mod proxy;
mod rig;
#[path = "../../../pos-lan/tests/support/till.rs"]
mod till;
