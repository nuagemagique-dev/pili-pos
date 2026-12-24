//! SQLite persistence: schema, migrations and typed queries, with the fiscal archive append-only.

#[cfg(feature = "handheld")]
pub mod handheld;
pub mod migrate;
pub mod queries;
pub mod schema;
mod schema_badges;
#[cfg(feature = "catalog-sync")]
mod schema_catalog;
mod schema_eft;
mod schema_favourites;
#[cfg(feature = "hubrise")]
mod schema_hubrise;
mod schema_integrity;
mod schema_invoicing;
mod schema_menu_sync;
mod schema_owner;
mod schema_signing;
mod schema_split;
mod schema_takeaway;
mod schema_till;
mod schema_weight;
mod schema_zones;
