//! The online orders of pili-pos, on the POS side.
//!
//! The POS no longer talks to `HubRise` (pili-api does): this crate
//! resolves an online order against the local menu (`webshop`), keeps
//! the local queues the `pos-pili-api` client drains (`outbox` for the
//! status changes, `inventory` for the sold-out products) and the
//! integration switch. Pure SQLite, no network.
//!
//! Strictly isolated from `pos-fiscal` - dine-in orders never reach
//! this crate.

pub mod errors;
pub mod inventory;
pub mod outbox;
pub mod pili_fields;
pub mod switch;
pub mod webshop;

pub use errors::HubriseError;
