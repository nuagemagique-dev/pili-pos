//! The LAN server of the till for the waiter handhelds.
//!
//! TLS, auth headers, limits and routing; the domain logic is in
//! `pos_engine::commands::handheld`. Contract:
//! `docs/internal/design/WAITER_HANDHELD_PLAN.md`, sections 2.1 and 2.2.
//!
//! [`Handhelds`] is what the shell holds: it starts and stops the server and
//! carries the settings page. It keeps no reference to the engine: a running
//! server holds a weak one and ends with `state.shutdown_token`, so the
//! engine can close.

mod addresses;
mod admin;
mod changes;
mod identity;
mod limits;
mod routes;
mod server;

pub use admin::{Handhelds, Options, PairingView, Status};
pub use pos_lan_types as types;
