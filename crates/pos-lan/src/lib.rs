//! The LAN server of the till for the waiter handhelds.
//!
//! TLS, auth headers, limits and routing; the domain logic is in
//! `pos_engine::commands::handheld`. Contract:
//! `docs/internal/design/WAITER_HANDHELD_PLAN.md`, sections 2.1 and 2.2.
//!
//! Stub: the server is work package WP4.

pub use pos_lan_types as types;
