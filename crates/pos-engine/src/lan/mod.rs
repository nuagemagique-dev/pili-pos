//! Looking at the till's local network: which addresses have a port open
//! ([`scan`]) and which FDMs announce themselves ([`mdns`]).
//!
//! Nothing here decides anything: an open port or an announcement is only an
//! address to try. `commands::network_devices` asks the device who it is.

pub mod mdns;
pub mod scan;
