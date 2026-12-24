//! The client core of the waiter handheld app, seen by Kotlin through `UniFFI`.
//!
//! A thin client: it orders and pays through the till and never talks to the
//! FDM. Contract: `docs/internal/design/WAITER_HANDHELD_PLAN.md`, section 2.6
//! with its amendments 2.9. Everything that must survive the app being
//! killed is on the disk before it is acted on (`store`).
//!
//! # Kotlin bindings
//!
//! Library mode, with the `uniffi-bindgen` of `android/rust` (same exact
//! `uniffi` version), from the unstripped library that gets packaged. On a
//! Linux host, from the root of the repository:
//!
//! ```sh
//! cargo build --locked -p pos-handheld --lib
//! cd android/rust
//! cargo run --locked -p uniffi-bindgen -- generate \
//!   --library ../../target/debug/libpos_handheld.so \
//!   --language kotlin --config ../../crates/pos-handheld/uniffi.toml \
//!   --out-dir /tmp/pos-handheld-kotlin --no-format
//! ```
//!
//! For the app: `cargo ndk -t arm64-v8a build --locked -p pos-handheld --lib
//! --profile android-release`, and that library after `--library`
//! (`target/aarch64-linux-android/android-release/libpos_handheld.so`).

uniffi::setup_scaffolding!();

mod background;
mod client;
mod core;
mod drafts;
pub mod error;
mod events;
mod payments;
mod printing;
mod store;
mod till;
mod tls;
mod types;

pub use crate::client::HandheldClient;
pub use crate::error::{ErrorView, HandheldError, SecretError, SecretStore};
#[doc(hidden)]
pub use crate::till::Timings;
pub use crate::types::*;
