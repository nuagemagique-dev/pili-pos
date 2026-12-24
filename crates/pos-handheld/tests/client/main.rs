//! The client core against a scripted till over TLS on loopback, behind a
//! proxy that loses requests and replies.
//!
//! The end-to-end tests against the real server and engine come with it
//! (plan, WP4 and WP5).
#![expect(
    clippy::unwrap_used,
    clippy::assert_is_empty,
    reason = "a panic is the assertion of a test"
)]

mod drafts;
mod payments;
mod printing;
mod rig;
mod session;
mod till;
mod tls;
