//! The client core against a scripted till over TLS on loopback, behind a
//! proxy that loses requests and replies.
//!
//! `e2e` has the same client against the real server and engine.
#![expect(
    clippy::unwrap_used,
    clippy::assert_is_empty,
    reason = "a panic is the assertion of a test"
)]

#[path = "../support/device.rs"]
mod device;
mod drafts;
mod payments;
mod printing;
mod rig;
mod session;
mod till;
mod tls;
