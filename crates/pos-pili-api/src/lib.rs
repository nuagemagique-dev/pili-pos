//! The POS side of the pili-api link (contract v1,
//! `docs/internal/design/EXTERNAL_ORDERS_API.md`).
//!
//! External orders (delivery platforms, the webshop) reach the POS only
//! through pili-api, which talks to the order hub. This crate:
//!
//! - pulls the orders that changed ([`poller`]) and hands each one to
//!   the online order rules of the POS, converted to the internal order
//!   model ([`convert`]);
//! - sends the status changes staff make ([`outbox`]) and the sold-out
//!   products ([`inventory`]);
//! - exports the local catalog when staff ask for it ([`catalog`]);
//! - journals every local menu edit per field ([`changes`], stable keys
//!   in [`keys`]) and pushes the journal ([`catalog_sync`], v1.1);
//! - pulls the dashboard's changes and merges them into the local menu,
//!   last write wins per field ([`catalog_pull`]);
//! - holds the changes of the keys waiting for a manual link in the
//!   dashboard ([`holds`]);
//! - asks pili-api to publish the merged catalog to the order hub when a
//!   manager presses "Synchroniser le menu" ([`catalog_publish`]), and
//!   takes the dashboard's sold-outs ([`inventory::pull`]);
//! - reads what the menu sync panel shows ([`catalog_status`]).
//!
//! The POS is the client only, and works the same without it: the
//! menu is local, and an order that cannot arrive is simply not there.
//! Nothing here signs; the fiscal rules stay in `pos-engine`.

pub mod catalog;
pub mod catalog_publish;
pub mod catalog_pull;
pub mod catalog_status;
pub mod catalog_sync;
pub mod changes;
pub mod client;
pub mod convert;
pub mod errors;
pub mod holds;
pub mod inventory;
pub mod keys;
pub mod outbox;
pub mod poller;
pub mod sync_state;
pub mod types;

pub use client::Client;
pub use errors::{ApiError, Result};
