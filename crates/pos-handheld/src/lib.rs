//! The client core of the waiter handheld app, seen by Kotlin through `UniFFI`.
//!
//! A thin client: it orders and pays through the till and never talks to the
//! FDM. Contract: `docs/internal/design/WAITER_HANDHELD_PLAN.md`, section 2.6.
//!
//! Stub: the client is work package WP5.

uniffi::setup_scaffolding!();
