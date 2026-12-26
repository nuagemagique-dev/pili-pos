//! Finding the shop's devices again when their IP address changes.
//!
//! `pos.json` holds the address of the FDM, the printers, the card terminal
//! and the scale. A router that restarts can give each of them another one.
//! This module follows them:
//!
//! - While a device answers, the till learns who it is: the `fdmId`, the
//!   printer's serial number or certificate, the `TerminalID` of a payment
//!   answer. A scale (Dialog 06) says nothing about itself.
//! - The status checks tell [`note`] when a device does not answer. The
//!   worker ([`run`]) then looks for it: the FDM's own announcement first
//!   ([`crate::lan::mdns`]), else the hosts of the till's /24 that have its
//!   port open ([`crate::lan::scan`]).
//! - A device that proves to be the same is followed at once. Anything less
//!   is offered on the screen and waits for a person
//!   ([`do_use_network_device`]): a scale, a device never identified, another
//!   printer or terminal, and an FDM reached over plain HTTP, where whoever
//!   answers can claim any `fdmId`.
//!
//! Two devices can also swap their addresses, so a device that comes back is
//! asked who it is before it is trusted again.
//!
//! The address found replaces the one of `pos.json` in memory and is kept in
//! the owner settings store (key `network_devices`, every change logged).
//! `pos.json` itself is never written: an installer who changes an address
//! there wins, because a stored address counts only for the `pos.json` value
//! it was found for. A host name or a public address is left alone.
//!
//! Nothing here signs or charges anything.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pos_core::config::{PaymentTerminalKind, PosConfig};
use pos_fiscal::fdm_client::{FdmClient, FdmError};
use pos_fiscal::http_tls::HttpTls;
use pos_print::transport::TcpPrinter;
use reqwest::Url;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::Notify;
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::commands::access::{self, Access};
use crate::commands::slip_printers::{KEY_SLIP_PRINTERS, SlipPrinters};
use crate::commands::{eft, errors, fdm_monitor, owner_settings, scale};
use crate::lan::{mdns, scan};
use crate::state::AppState;

/// The key of the found addresses in the owner settings store.
pub const KEY_NETWORK_DEVICES: &str = "network_devices";

/// The host of `fdm_url` (`https://auto/graphql`) of an installation that
/// does not know its FDM's address: the till lists the FDMs that announce
/// themselves.
pub const AUTO_HOST: &str = "auto";

/// How long the FDMs have to answer the question of who is there.
const BROWSE_TIME: Duration = Duration::from_millis(1500);

/// How long one FDM found has to say who it is.
const ASK_FDM: Duration = Duration::from_secs(4);

/// Rounds of search at the normal pace; four times slower after them.
const QUICK_ROUNDS: u32 = 10;

/// Rounds of search for a device whose address now belongs to an unknown
/// one, before that one is taken for its replacement.
const ROUNDS_BEFORE_REPLACED: u32 = 5;

// ── Which device ───────────────────────────────────────────────

/// A device of the till that has an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Fdm,
    TicketPrinter,
    KitchenPrinter,
    /// A printer of the settings list, by its id.
    SlipPrinter(i64),
    PaymentTerminal,
    Scale,
}

impl Role {
    fn name(self) -> String {
        match self {
            Role::Fdm => "fdm".into(),
            Role::TicketPrinter => "printer".into(),
            Role::KitchenPrinter => "kitchen_printer".into(),
            Role::SlipPrinter(id) => format!("slip_printer:{id}"),
            Role::PaymentTerminal => "payment_terminal".into(),
            Role::Scale => "scale".into(),
        }
    }

    fn of_name(name: &str) -> Option<Self> {
        Some(match name {
            "fdm" => Role::Fdm,
            "printer" => Role::TicketPrinter,
            "kitchen_printer" => Role::KitchenPrinter,
            "payment_terminal" => Role::PaymentTerminal,
            "scale" => Role::Scale,
            other => Role::SlipPrinter(other.strip_prefix("slip_printer:")?.parse().ok()?),
        })
    }

    fn is_printer(self) -> bool {
        matches!(
            self,
            Role::TicketPrinter | Role::KitchenPrinter | Role::SlipPrinter(_)
        )
    }
}

// ── Who it is ──────────────────────────────────────────────────

/// What a device said about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Identity {
    /// The `fdmId`, the serial number or the `TerminalID`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    /// SHA-256 of a printer's certificate, in hexadecimal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    certificate: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Likeness {
    Same,
    Other,
    /// One of the two said nothing that can be compared.
    Unknown,
}

impl Identity {
    fn of_id(id: &str) -> Self {
        Self {
            id: Some(id.to_string()),
            certificate: None,
        }
    }

    fn is_empty(&self) -> bool {
        self.id.is_none() && self.certificate.is_none()
    }

    /// The id decides when both have one; two printers could leave the
    /// factory with one certificate, never with one serial number.
    fn compare(&self, other: &Self) -> Likeness {
        let alike = |same: bool| {
            if same {
                Likeness::Same
            } else {
                Likeness::Other
            }
        };
        match (&self.id, &other.id, &self.certificate, &other.certificate) {
            (Some(a), Some(b), _, _) => alike(a == b),
            // A printer may make itself a new certificate: another one
            // does not say that it is another printer.
            (_, _, Some(a), Some(b)) if a == b => Likeness::Same,
            _ => Likeness::Unknown,
        }
    }

    /// `self` with what `newer` adds.
    fn completed(&self, newer: &Self) -> Self {
        Self {
            id: newer.id.clone().or_else(|| self.id.clone()),
            certificate: newer
                .certificate
                .clone()
                .or_else(|| self.certificate.clone()),
        }
    }
}

/// A device as the store keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stored {
    /// The value of `pos.json` this entry stands for.
    configured: String,
    /// Where the device is; equal to `configured` until it moves.
    address: String,
    #[serde(default)]
    identity: Identity,
}

/// The stored document: one entry per role name.
type Book = BTreeMap<String, Stored>;

/// Put the addresses found earlier in place of those of `pos.json`. Called
/// when the engine opens; a failure leaves the configuration as it is.
pub fn apply(config: &mut PosConfig, db: &Connection) {
    let book: Book = match owner_settings::get(db, KEY_NETWORK_DEVICES) {
        Ok(book) => book,
        Err(e) => {
            tracing::warn!(%e, "network devices: stored addresses not read");
            return;
        }
    };
    for (name, stored) in book {
        let Some(role) = Role::of_name(&name) else {
            continue;
        };
        if let Some(address) = configured(config, role)
            && *address == stored.configured
            && *address != stored.address
        {
            tracing::info!(device = %name, address = %stored.address, "using the address found earlier");
            *address = stored.address;
        }
    }
}

/// The address of a role `pos.json` holds.
fn configured(config: &mut PosConfig, role: Role) -> Option<&mut String> {
    match role {
        Role::Fdm => Some(&mut config.fdm_url),
        Role::TicketPrinter => config.printer_address.as_mut(),
        Role::KitchenPrinter => config.kitchen_printer_address.as_mut(),
        Role::PaymentTerminal => config
            .payment_terminal
            .as_mut()
            .filter(|t| t.kind == PaymentTerminalKind::CcvOpi)
            .and_then(|t| t.address.as_mut()),
        Role::Scale => config.scale.as_mut().map(|s| &mut s.tcp_address),
        Role::SlipPrinter(_) => None,
    }
}

// ── Addresses ──────────────────────────────────────────────────

/// The IPv4 address and port of `address` when a device of the shop can have
/// it; `None` for a host name or a public address, which are not followed.
fn local_socket(role: Role, address: &str) -> Option<SocketAddrV4> {
    let socket = if role == Role::Fdm {
        let url = Url::parse(address).ok()?;
        SocketAddrV4::new(url.host_str()?.parse().ok()?, url.port_or_known_default()?)
    } else {
        let address = address.trim();
        let address = address.strip_prefix("tcp://").unwrap_or(address);
        match address.parse::<SocketAddrV4>() {
            Ok(socket) => socket,
            Err(_) if role.is_printer() => SocketAddrV4::new(
                address.parse().ok()?,
                pos_print::transport::DEFAULT_PRINTER_PORT,
            ),
            Err(_) => return None,
        }
    };
    scan::is_local(*socket.ip()).then_some(socket)
}

/// Whether `address` stands for an FDM still to be chosen ([`AUTO_HOST`]).
pub(crate) fn is_auto(role: Role, address: &str) -> bool {
    role == Role::Fdm && Url::parse(address).is_ok_and(|u| u.host_str() == Some(AUTO_HOST))
}

/// `address` with the machine at `ip` instead; the port and the way it is
/// written stay.
fn at_host(role: Role, address: &str, ip: Ipv4Addr) -> Option<String> {
    let old = local_socket(role, address)?;
    Some(address.replacen(&old.ip().to_string(), &ip.to_string(), 1))
}

/// The URL of an announced FDM. The scheme is the configured one: an FDM
/// known over HTTPS is never followed to plain HTTP.
fn announced_url(configured: &str, fdm: &mdns::AnnouncedFdm) -> Option<String> {
    let mut url = Url::parse(configured).ok()?;
    if fdm.https != (url.scheme() == "https") {
        return None;
    }
    url.set_ip_host((*fdm.address.ip()).into()).ok()?;
    url.set_port(Some(fdm.address.port())).ok()?;
    url.set_path(&fdm.path);
    Some(url.into())
}

/// A device and the address it is used at now.
#[derive(Debug, Clone)]
struct Device {
    role: Role,
    /// The name of a printer of the settings list.
    name: Option<String>,
    address: String,
}

/// The devices of the till whose address can be followed.
fn devices(state: &AppState) -> Result<Vec<Device>, String> {
    let list: SlipPrinters = {
        let db = state.db.lock().map_err(errors::internal)?;
        owner_settings::get(&db, KEY_SLIP_PRINTERS)?
    };
    let mut config = state.config.lock().map_err(errors::internal)?.clone();
    let mut found = Vec::new();
    for role in [
        Role::Fdm,
        Role::TicketPrinter,
        Role::KitchenPrinter,
        Role::PaymentTerminal,
        Role::Scale,
    ] {
        if let Some(address) = configured(&mut config, role) {
            found.push(Device {
                role,
                name: None,
                address: address.clone(),
            });
        }
    }
    found.extend(list.printers.into_iter().map(|p| Device {
        role: Role::SlipPrinter(p.id),
        name: Some(p.name),
        address: p.address,
    }));
    found.retain(|d| local_socket(d.role, &d.address).is_some() || is_auto(d.role, &d.address));
    Ok(found)
}

fn book(state: &AppState) -> Result<Book, String> {
    let db = state.db.lock().map_err(errors::internal)?;
    owner_settings::get(&db, KEY_NETWORK_DEVICES)
}

/// What is known of the device used at `address`.
fn known(book: &Book, role: Role, address: &str) -> Identity {
    book.get(&role.name())
        .filter(|s| s.address == address)
        .map(|s| s.identity.clone())
        .unwrap_or_default()
}

// ── What the till remembers while it runs ──────────────────────

/// How sure the till is that a device found is the one it lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateMatch {
    /// It says it is the same device, without proof (an FDM over HTTP).
    Same,
    /// It does not say who it is.
    Unknown,
    /// It says it is another device: a replacement?
    Other,
}

/// A device found that a person may choose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCandidate {
    /// What [`do_use_network_device`] takes.
    pub address: String,
    /// Its IP address, for the screen.
    pub host: String,
    /// The `fdmId`, serial number or `TerminalID` it gave.
    pub id: Option<String>,
    pub likeness: CandidateMatch,
}

#[derive(Debug, Clone)]
struct Candidate {
    shown: DeviceCandidate,
    identity: Identity,
}

#[derive(Debug, Default)]
struct Lost {
    rounds: u32,
    /// Its address answers, but as another device.
    taken: bool,
    candidates: Vec<Candidate>,
}

#[derive(Debug, Default)]
struct Memory {
    lost: BTreeMap<Role, Lost>,
    /// The address at which each device was last recognised or learned.
    checked: BTreeMap<Role, String>,
    /// Devices that answer and have to say who they are.
    to_check: BTreeSet<Role>,
    last_search: Option<Instant>,
}

/// The runtime side of this module, in [`AppState::network`].
#[derive(Debug)]
pub struct NetworkState {
    memory: Mutex<Memory>,
    wake: Notify,
    /// Where the FDMs are asked for ([`mdns::MDNS_GROUP`]); tests put a mock.
    pub mdns_group: Mutex<SocketAddr>,
}

impl Default for NetworkState {
    fn default() -> Self {
        Self {
            memory: Mutex::default(),
            wake: Notify::new(),
            mdns_group: Mutex::new(mdns::MDNS_GROUP),
        }
    }
}

impl NetworkState {
    fn memory(&self) -> std::sync::MutexGuard<'_, Memory> {
        self.memory
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Whether a device answered a status check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Heard {
    Yes,
    No,
}

impl From<bool> for Heard {
    fn from(answers: bool) -> Self {
        if answers { Self::Yes } else { Self::No }
    }
}

/// A status check of the device used at `address` ended: does it answer?
/// Cheap and without I/O; the worker does the rest.
pub(crate) fn note(state: &AppState, role: Role, address: &str, heard: impl Into<Heard>) {
    if local_socket(role, address).is_none() && !is_auto(role, address) {
        return;
    }
    let mut memory = state.network.memory();
    let wake = if heard.into() == Heard::Yes {
        let was_lost = memory.lost.get(&role).is_some_and(|l| !l.taken);
        if role == Role::Scale {
            // It cannot say who it is: an answer is all there is.
            memory.lost.remove(&role);
            false
        } else {
            let new_here = memory.checked.get(&role).is_none_or(|a| a != address);
            (was_lost || new_here) && memory.to_check.insert(role)
        }
    } else if let Entry::Vacant(entry) = memory.lost.entry(role) {
        tracing::warn!(device = %role.name(), "no answer: looking for it on the network");
        entry.insert(Lost::default());
        true
    } else {
        false
    };
    drop(memory);
    if wake {
        state.network.wake.notify_one();
    }
}

/// The FDM at `url` answered a status query as `id`. An `fdm_id` pinned in
/// `pos.json` says which FDM is ours; else the first one that answers does.
pub(crate) fn note_fdm(state: &AppState, url: &str, pinned: Option<&str>, id: &str) {
    if local_socket(Role::Fdm, url).is_none() {
        return;
    }
    let (role, url) = (Role::Fdm, url.to_string());
    if state.network.memory().checked.get(&role) == Some(&url)
        && !state.network.memory().lost.contains_key(&role)
        && book(state).is_ok_and(|b| known(&b, role, &url).id.as_deref() == Some(id))
    {
        return;
    }
    let ours = match pinned {
        Some(pinned) => Identity::of_id(pinned.trim()),
        None => match book(state) {
            Ok(book) => known(&book, role, &url),
            Err(_) => return,
        },
    };
    let here = Identity::of_id(id);
    if ours.compare(&here) == Likeness::Other {
        taken_by_another(state, role, &url);
    } else {
        recognised(state, role, &url, &here);
    }
}

/// The device used at `address` is the right one: remember who it is.
fn recognised(state: &AppState, role: Role, address: &str, identity: &Identity) {
    {
        let mut memory = state.network.memory();
        memory.lost.remove(&role);
        memory.checked.insert(role, address.to_string());
    }
    let learned = state.db.lock().map_err(errors::internal).and_then(|db| {
        let mut book: Book = owner_settings::get(&db, KEY_NETWORK_DEVICES)?;
        let completed = known(&book, role, address).completed(identity);
        if completed.is_empty() {
            return Ok(false);
        }
        let configured = match book.remove(&role.name()) {
            Some(stored) if stored.address == address => stored.configured,
            _ => address.to_string(),
        };
        book.insert(
            role.name(),
            Stored {
                configured,
                address: address.to_string(),
                identity: completed,
            },
        );
        owner_settings::set(&db, KEY_NETWORK_DEVICES, &book, None)
    });
    match learned {
        Ok(true) => tracing::info!(device = %role.name(), id = ?identity.id, "device identified"),
        Ok(false) => {}
        Err(e) => tracing::warn!(device = %role.name(), %e, "device identity not stored"),
    }
}

fn taken_by_another(state: &AppState, role: Role, address: &str) {
    let mut memory = state.network.memory();
    let lost = memory.lost.entry(role).or_default();
    if !lost.taken {
        lost.taken = true;
        tracing::warn!(device = %role.name(), %address, "another device answers at this address");
        drop(memory);
        state.network.wake.notify_one();
    }
}

/// The card terminal at `address` signed a payment answer as `id`.
pub(crate) fn note_terminal(state: &AppState, address: &str, id: &str) {
    if local_socket(Role::PaymentTerminal, address).is_some() {
        recognised(state, Role::PaymentTerminal, address, &Identity::of_id(id));
    }
}

// ── Asking a device who it is ──────────────────────────────────

/// The result of asking a device: `None` when nothing usable answers there.
type Asked = Option<Identity>;

async fn ask_printer(address: String, wait: Duration) -> Asked {
    let said = TcpPrinter::new(&address)
        .with_status_timeout(wait)
        .identify()
        .await
        .ok()?;
    Some(Identity {
        id: said.serial,
        certificate: said.certificate.map(|der| hex::encode(Sha256::digest(der))),
    })
}

/// The FDM at `url`, `None` when no FDM answers there or, with `expected`,
/// when it is another one.
///
/// Over HTTPS the client checks the certificate (the configured CA, and the
/// `fdmId` it is made for) before it sends anything. Over HTTP nobody can be
/// checked, so the POS's token stays home.
async fn ask_fdm(
    config: &PosConfig,
    http_tls: &HttpTls,
    url: &str,
    expected: Option<&str>,
    announced: Option<&str>,
) -> Asked {
    let mut config = config.clone();
    config.fdm_url = url.to_string();
    config.fdm_id = expected.map(str::to_string);
    let https = url.starts_with("https://");
    if !https {
        config.fdm_token_file = None;
    }
    let client = FdmClient::from_config_with(&config, http_tls);
    let asked = client.status_with_language(pos_fiscal::types::Language::Fr);
    let id = match tokio::time::timeout(ASK_FDM, asked).await {
        Ok(Ok(status)) => status.device.fdm_id,
        // An FDM that wants a token first: only its announcement names it.
        Ok(Err(FdmError::Refused { .. } | FdmError::GraphQl(_))) if !https => {
            announced?.to_string()
        }
        _ => return None,
    };
    expected
        .is_none_or(|e| e == id)
        .then(|| Identity::of_id(&id))
}

/// The scheme proves the FDM only with a CA of its own: HTTPS on the
/// platform's trust would take any public certificate.
fn fdm_is_proven(config: &PosConfig, url: &str) -> bool {
    url.starts_with("https://") && config.fdm_ca_file.is_some()
}

/// Ask the device of `role` at `address`. `Err` when it must not be asked
/// now (a payment holds the terminal).
async fn ask(state: &AppState, role: Role, address: &str) -> Result<Asked, ()> {
    match role {
        Role::Fdm => {
            let config = state.config.lock().map_err(|_| ())?.clone();
            Ok(ask_fdm(&config, &state.http_tls, address, None, None).await)
        }
        Role::TicketPrinter | Role::KitchenPrinter | Role::SlipPrinter(_) => {
            Ok(ask_printer(address.to_string(), state.timers.printer_status_read).await)
        }
        Role::PaymentTerminal => eft::who_is_at(state, address).await.map(|answer| {
            answer.map(|id| Identity {
                id,
                certificate: None,
            })
        }),
        Role::Scale => Ok(scale::answers_at(state, address)
            .await
            .then(Identity::default)),
    }
}

// ── The search ─────────────────────────────────────────────────

/// The worker: waits for [`note`], then searches until every device is back.
/// Returns when the shutdown token is cancelled.
pub async fn run(state: Arc<AppState>) {
    loop {
        let next = next_round(&state);
        tokio::select! {
            () = state.shutdown_token.cancelled() => return,
            () = state.network.wake.notified() => {}
            () = async {
                match next {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            } => {}
        }
        tokio::select! {
            () = state.shutdown_token.cancelled() => return,
            result = pass(&state) => {
                if let Err(e) = result {
                    tracing::warn!(%e, "network devices: search failed");
                }
            }
        }
    }
}

/// When the next round of the search is due, `None` with nothing lost.
fn next_round(state: &AppState) -> Option<Instant> {
    let memory = state.network.memory();
    let rounds = memory.lost.values().map(|l| l.rounds).min()?;
    let base = state.timers.network_search;
    let pause = if rounds < QUICK_ROUNDS {
        base
    } else {
        base * 4
    };
    Some(
        memory
            .last_search
            .map_or_else(Instant::now, |at| at + pause),
    )
}

/// One turn of the worker: recognise the devices that answer, then look for
/// the lost ones when a round is due.
async fn pass(state: &Arc<AppState>) -> Result<(), String> {
    let to_check = std::mem::take(&mut state.network.memory().to_check);
    let all = devices(state)?;
    for device in all.iter().filter(|d| to_check.contains(&d.role)) {
        check_in_place(state, device).await?;
    }
    if next_round(state).is_some_and(|at| at <= Instant::now()) {
        search(state).await?;
    }
    Ok(())
}

/// Whether the device used at its address is still the one it was.
async fn check_in_place(state: &AppState, device: &Device) -> Result<(), String> {
    let known = known(&book(state)?, device.role, &device.address);
    if device.role == Role::PaymentTerminal && known.is_empty() {
        // Learned from its payments: a terminal is not asked for nothing.
        let mut memory = state.network.memory();
        memory.lost.remove(&device.role);
        memory.checked.insert(device.role, device.address.clone());
        return Ok(());
    }
    match ask(state, device.role, &device.address).await {
        // Busy: the next status check brings it here again.
        Err(()) => {}
        Ok(None) => note(state, device.role, &device.address, false),
        Ok(Some(here)) if known.compare(&here) == Likeness::Other => {
            taken_by_another(state, device.role, &device.address);
        }
        Ok(Some(here)) => recognised(state, device.role, &device.address, &here),
    }
    Ok(())
}

/// A device found at an address it is not used at.
#[derive(Debug, Clone)]
struct Found {
    address: String,
    ip: Ipv4Addr,
    identity: Identity,
    /// What it says is proven or cannot mislead (see the module).
    proven: bool,
}

/// A device that changes address.
#[derive(Debug)]
struct Move {
    role: Role,
    from: String,
    to: String,
    identity: Identity,
}

async fn search(state: &Arc<AppState>) -> Result<(), String> {
    state.network.memory().last_search = Some(Instant::now());
    let all = devices(state)?;
    let stored = book(state)?;
    // First where they were: most devices only come back late.
    for device in &all {
        let waits = {
            let memory = state.network.memory();
            memory.lost.get(&device.role).is_some_and(|l| !l.taken)
        };
        if waits && !is_auto(device.role, &device.address) {
            back_in_place(state, device, &stored).await;
        }
    }
    let lost: Vec<Device> = {
        let mut memory = state.network.memory();
        // A device taken out of the settings is not looked for.
        memory
            .lost
            .retain(|role, _| all.iter().any(|d| d.role == *role));
        all.iter()
            .filter(|d| memory.lost.contains_key(&d.role))
            .cloned()
            .collect()
    };
    if lost.is_empty() {
        return Ok(());
    }

    // The other devices tell where the shop's network is, too.
    let near: Vec<Ipv4Addr> = all
        .iter()
        .filter_map(|d| local_socket(d.role, &d.address))
        .map(|s| *s.ip())
        .collect();
    let own = scan::own_addresses(&near);
    if own.is_empty() {
        tracing::debug!("network devices: the till itself has no network");
        return Ok(());
    }

    let mut moves = Vec::new();
    let mut offers: BTreeMap<Role, Vec<Candidate>> = BTreeMap::new();
    let mut fdms = Vec::new();
    if let Some(fdm) = lost.iter().find(|d| d.role == Role::Fdm) {
        fdms = announced_fdms(state, fdm, &stored, &own).await?;
    }
    // An FDM that announced itself needs no scan of its port.
    let to_scan = lost
        .iter()
        .filter(|d| d.role != Role::Fdm || fdms.is_empty());
    let open = scan::open_ports(&scan::hosts(&own), &ports(to_scan)).await;
    let printers = found_printers(state, &lost, &open).await;
    for device in &lost {
        let found = match device.role {
            Role::Fdm if fdms.is_empty() => scanned_fdms(state, device, &stored, &open).await?,
            Role::Fdm => std::mem::take(&mut fdms),
            role if role.is_printer() => printers.get(&device.address).cloned().unwrap_or_default(),
            _ => found_by_asking(state, device, &open).await,
        };
        let known = known_or_pinned(state, &stored, device);
        let found = free(found, device, &all, &lost, &stored);
        match choose(device.role, &known, found) {
            Choice::Follow(found) => moves.push(Move {
                role: device.role,
                from: device.address.clone(),
                to: found.address,
                identity: found.identity,
            }),
            Choice::Offer(candidates) => {
                offers.insert(device.role, candidates);
            }
        }
    }

    let followed = follow(state, with_shared(moves, &all), None)?;
    let mut replaced = Vec::new();
    {
        let mut memory = state.network.memory();
        for device in &lost {
            if followed.contains(&device.role) {
                continue;
            }
            if let Some(entry) = memory.lost.get_mut(&device.role) {
                entry.rounds = entry.rounds.saturating_add(1);
                entry.candidates = offers.remove(&device.role).unwrap_or_default();
                if entry.taken && entry.rounds >= ROUNDS_BEFORE_REPLACED {
                    replaced.push(device.clone());
                }
            }
        }
    }
    for device in replaced {
        accept_replacement(state, &device, &all, &stored).await;
    }
    if followed.contains(&Role::Fdm) {
        // The light turns green now, not at the next poll.
        let _ = fdm_monitor::do_fdm_check_now(state).await;
    }
    Ok(())
}

/// What is known of the FDM is what `pos.json` pins, when it does.
fn known_or_pinned(state: &AppState, stored: &Book, device: &Device) -> Identity {
    if device.role == Role::Fdm
        && let Ok(config) = state.config.lock()
        && let Some(pinned) = config.fdm_id.as_deref().map(str::trim)
        && !pinned.is_empty()
    {
        return Identity::of_id(pinned);
    }
    known(stored, device.role, &device.address)
}

/// A lost device that answers again at its address.
async fn back_in_place(state: &AppState, device: &Device, stored: &Book) {
    let Ok(Some(here)) = ask(state, device.role, &device.address).await else {
        return;
    };
    if known_or_pinned(state, stored, device).compare(&here) == Likeness::Other {
        taken_by_another(state, device.role, &device.address);
        return;
    }
    recognised(state, device.role, &device.address, &here);
    if device.role == Role::Fdm {
        let _ = fdm_monitor::do_fdm_check_now(state).await;
    }
}

/// The unknown device at a lost one's address took its place for good (a
/// printer changed for a new one behind a fixed address): learn it. Never
/// when it is another device of this till, and never an FDM `pos.json` pins.
async fn accept_replacement(state: &AppState, device: &Device, all: &[Device], stored: &Book) {
    let pinned = device.role == Role::Fdm
        && state
            .config
            .lock()
            .is_ok_and(|c| c.fdm_id.as_deref().is_some_and(|id| !id.trim().is_empty()));
    if pinned {
        return;
    }
    let Ok(Some(here)) = ask(state, device.role, &device.address).await else {
        return;
    };
    let elsewhere = all.iter().any(|other| {
        other.address != device.address
            && known(stored, other.role, &other.address).compare(&here) == Likeness::Same
    });
    if !elsewhere {
        tracing::warn!(device = %device.role.name(), id = ?here.id, "taken for its replacement");
        recognised(state, device.role, &device.address, &here);
    }
}

/// The ports of `lost`.
fn ports<'a>(lost: impl Iterator<Item = &'a Device>) -> BTreeSet<u16> {
    let mut ports = BTreeSet::new();
    for device in lost {
        let Some(socket) = local_socket(device.role, &device.address) else {
            continue;
        };
        ports.insert(socket.port());
        if device.role.is_printer() && socket.port() == pos_print::transport::DEFAULT_PRINTER_PORT {
            ports.insert(pos_print::lane::Ports::default().tls);
        }
    }
    ports
}

async fn announced_fdms(
    state: &AppState,
    device: &Device,
    stored: &Book,
    own: &[Ipv4Addr],
) -> Result<Vec<Found>, String> {
    let group = *state.network.mdns_group.lock().map_err(errors::internal)?;
    let known = known_or_pinned(state, stored, device);
    let urls = mdns::browse_fdms(group, own, BROWSE_TIME)
        .await
        .into_iter()
        // Which one to ask; what it answers decides.
        .filter(|fdm| known.id.as_ref().is_none_or(|id| *id == fdm.id))
        .filter_map(|fdm| {
            let url = announced_url(&device.address, &fdm)?;
            Some((*fdm.address.ip(), url, Some(fdm.id)))
        })
        .collect();
    ask_fdms(state, urls, known.id.as_deref()).await
}

async fn scanned_fdms(
    state: &AppState,
    device: &Device,
    stored: &Book,
    open: &[SocketAddrV4],
) -> Result<Vec<Found>, String> {
    let known = known_or_pinned(state, stored, device);
    let Some(port) = local_socket(device.role, &device.address).map(|s| s.port()) else {
        return Ok(Vec::new());
    };
    let urls = open
        .iter()
        .filter(|s| s.port() == port)
        .filter_map(|s| {
            let url = at_host(device.role, &device.address, *s.ip())?;
            Some((*s.ip(), url, None))
        })
        .collect();
    ask_fdms(state, urls, known.id.as_deref()).await
}

async fn ask_fdms(
    state: &AppState,
    urls: Vec<(Ipv4Addr, String, Option<String>)>,
    expected: Option<&str>,
) -> Result<Vec<Found>, String> {
    let config = Arc::new(state.config.lock().map_err(errors::internal)?.clone());
    let mut asked = JoinSet::new();
    for (ip, address, announced) in urls {
        let config = Arc::clone(&config);
        let http_tls = state.http_tls.clone();
        let expected = expected.map(str::to_string);
        asked.spawn(async move {
            // Its certificate must bear out the name it announces.
            let claimed = announced
                .as_deref()
                .filter(|_| address.starts_with("https://"));
            let identity = ask_fdm(
                &config,
                &http_tls,
                &address,
                expected.as_deref().or(claimed),
                announced.as_deref(),
            )
            .await?;
            Some(Found {
                proven: fdm_is_proven(&config, &address),
                address,
                ip,
                identity,
            })
        });
    }
    Ok(collected(asked).await)
}

async fn collected<T: Send + 'static>(mut asked: JoinSet<Option<T>>) -> Vec<T> {
    let mut found = Vec::new();
    while let Some(answer) = asked.join_next().await {
        found.extend(answer.ok().flatten());
    }
    found
}

/// The printers at the open addresses, for each address lost (several roles
/// may share a printer).
async fn found_printers(
    state: &AppState,
    lost: &[Device],
    open: &[SocketAddrV4],
) -> HashMap<String, Vec<Found>> {
    let mut asked = JoinSet::new();
    let lost: BTreeSet<&String> = lost
        .iter()
        .filter(|d| d.role.is_printer())
        .map(|d| &d.address)
        .collect();
    for from in lost {
        let role = Role::TicketPrinter;
        let Some(port) = local_socket(role, from).map(|s| s.port()) else {
            continue;
        };
        let tls = pos_print::lane::Ports::default().tls;
        let any = port == pos_print::transport::DEFAULT_PRINTER_PORT;
        let hosts: BTreeSet<Ipv4Addr> = open
            .iter()
            .filter(|s| s.port() == port || any && s.port() == tls)
            .map(|s| *s.ip())
            .collect();
        for ip in hosts {
            let Some(address) = at_host(role, from, ip) else {
                continue;
            };
            let from = from.clone();
            let wait = state.timers.printer_status_read;
            asked.spawn(async move {
                let identity = ask_printer(address.clone(), wait).await?;
                let found = Found {
                    address,
                    ip,
                    identity,
                    proven: true,
                };
                Some((from, found))
            });
        }
    }
    let mut found: HashMap<String, Vec<Found>> = HashMap::new();
    for (from, printer) in collected(asked).await {
        found.entry(from).or_default().push(printer);
    }
    found
}

/// The terminals or scales at the open addresses, one after the other.
async fn found_by_asking(state: &AppState, device: &Device, open: &[SocketAddrV4]) -> Vec<Found> {
    let mut found = Vec::new();
    let Some(port) = local_socket(device.role, &device.address).map(|s| s.port()) else {
        return found;
    };
    for socket in open.iter().filter(|s| s.port() == port) {
        let Some(address) = at_host(device.role, &device.address, *socket.ip()) else {
            continue;
        };
        if let Ok(Some(identity)) = ask(state, device.role, &address).await {
            found.push(Found {
                address,
                ip: *socket.ip(),
                identity,
                // A person confirms a payment terminal at another address.
                proven: device.role != Role::PaymentTerminal,
            });
        }
    }
    found
}

/// `found` without the address the device has now and without the other
/// devices of this till: those in use, and those that say they are one.
fn free(
    found: Vec<Found>,
    device: &Device,
    all: &[Device],
    lost: &[Device],
    stored: &Book,
) -> Vec<Found> {
    let mut free: Vec<Found> = found
        .into_iter()
        .filter(|f| f.address != device.address)
        .filter(|f| {
            !all.iter().any(|other| {
                if other.address == device.address
                    || other.role.is_printer() != device.role.is_printer()
                {
                    return false;
                }
                let its = known(stored, other.role, &other.address);
                let in_use =
                    other.address == f.address && !lost.iter().any(|l| l.role == other.role);
                let ours = known(stored, device.role, &device.address);
                // A printer can have two roles, one of them moved already.
                (in_use || its.compare(&f.identity) == Likeness::Same)
                    && ours.compare(&f.identity) != Likeness::Same
            })
        })
        .collect();
    free.sort_by_key(|f| f.ip);
    free
}

enum Choice {
    /// The device itself, without a doubt.
    Follow(Found),
    /// For a person to choose, maybe nothing.
    Offer(Vec<Candidate>),
}

/// The one device that is proven to be the known one is followed. An FDM on
/// cable and Wi-Fi at once answers at two addresses, each proven by its
/// certificate: the first is taken, and the other is found if that one stops.
/// Two printers or terminals that give the same number stay a doubt.
fn choose(role: Role, known: &Identity, found: Vec<Found>) -> Choice {
    let mut same = found
        .iter()
        .filter(|f| f.proven && known.compare(&f.identity) == Likeness::Same);
    if let Some(first) = same.next()
        && (role == Role::Fdm || same.next().is_none())
    {
        return Choice::Follow(first.clone());
    }
    Choice::Offer(
        found
            .into_iter()
            .map(|f| Candidate {
                shown: DeviceCandidate {
                    host: f.ip.to_string(),
                    id: f.identity.id.clone(),
                    likeness: match known.compare(&f.identity) {
                        Likeness::Same => CandidateMatch::Same,
                        Likeness::Other => CandidateMatch::Other,
                        Likeness::Unknown => CandidateMatch::Unknown,
                    },
                    address: f.address,
                },
                identity: f.identity,
            })
            .collect(),
    )
}

/// `moves` and, for a printer that has several roles (one address), the
/// same move for the others.
fn with_shared(mut moves: Vec<Move>, all: &[Device]) -> Vec<Move> {
    let mut shared = Vec::new();
    for step in moves.iter().filter(|s| s.role.is_printer()) {
        for device in all {
            if device.role.is_printer()
                && device.address == step.from
                && !moves.iter().any(|m| m.role == device.role)
            {
                shared.push(Move {
                    role: device.role,
                    from: step.from.clone(),
                    to: step.to.clone(),
                    identity: step.identity.clone(),
                });
            }
        }
    }
    moves.extend(shared);
    moves
}

/// Use the new addresses, all at once: two printers may have swapped theirs.
/// A device whose address was changed meanwhile keeps the change. Returns
/// the roles that moved.
fn follow(
    state: &AppState,
    moves: Vec<Move>,
    changed_by: Option<&str>,
) -> Result<BTreeSet<Role>, String> {
    let mut followed = BTreeSet::new();
    if moves.is_empty() {
        return Ok(followed);
    }
    {
        let db = state.db.lock().map_err(errors::internal)?;
        let mut config = state.config.lock().map_err(errors::internal)?;
        let mut next = config.clone();
        let mut book: Book = owner_settings::get(&db, KEY_NETWORK_DEVICES)?;
        let mut list: SlipPrinters = owner_settings::get(&db, KEY_SLIP_PRINTERS)?;
        let mut list_changed = false;
        for step in &moves {
            let place = match step.role {
                Role::SlipPrinter(id) => list
                    .printers
                    .iter_mut()
                    .find(|p| p.id == id)
                    .map(|p| &mut p.address),
                role => configured(&mut next, role),
            };
            let Some(place) = place.filter(|a| **a == step.from) else {
                continue;
            };
            place.clone_from(&step.to);
            list_changed |= matches!(step.role, Role::SlipPrinter(_));
            let name = step.role.name();
            let configured = match book.get(&name) {
                Some(stored) if stored.address == step.from => stored.configured.clone(),
                _ => step.from.clone(),
            };
            book.insert(
                name,
                Stored {
                    configured,
                    address: step.to.clone(),
                    identity: step.identity.clone(),
                },
            );
            followed.insert(step.role);
        }
        let tx = db.unchecked_transaction().map_err(errors::internal)?;
        owner_settings::set(&tx, KEY_NETWORK_DEVICES, &book, changed_by)?;
        if list_changed {
            owner_settings::set(&tx, KEY_SLIP_PRINTERS, &list, changed_by)?;
        }
        tx.commit().map_err(errors::internal)?;
        *config = next;
    }
    let mut memory = state.network.memory();
    for step in moves.iter().filter(|s| followed.contains(&s.role)) {
        tracing::warn!(
            device = %step.role.name(), from = %step.from, to = %step.to, id = ?step.identity.id,
            by_hand = changed_by.is_some(), "device found at a new address"
        );
        memory.lost.remove(&step.role);
        memory.to_check.remove(&step.role);
        memory.checked.insert(step.role, step.to.clone());
        if step.role.is_printer() {
            TcpPrinter::new(&step.from).forget_lane();
            TcpPrinter::new(&step.to).forget_lane();
        }
    }
    Ok(followed)
}

// ── Commands ───────────────────────────────────────────────────

/// Where a device of the till stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkDeviceState {
    /// It answers, or was not asked yet.
    Ok,
    /// Looked for; nothing to choose from yet.
    Searching,
    /// Found something a person must confirm.
    Choose,
}

/// A device of the till and its address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkDevice {
    /// `fdm`, `printer`, `kitchen_printer`, `slip_printer:<id>`,
    /// `payment_terminal` or `scale`.
    pub role: String,
    /// The name of a printer of the settings list.
    pub name: Option<String>,
    /// Its IP address; `None` for an FDM never found (`auto`).
    pub host: Option<String>,
    /// Its `fdmId`, serial number or `TerminalID`, once known.
    pub id: Option<String>,
    pub state: NetworkDeviceState,
    pub candidates: Vec<DeviceCandidate>,
}

/// The devices of the till whose address can be followed. No login: the
/// start-up checks and the lights show them, like the printers' state.
pub fn do_get_network_devices(state: &AppState) -> Result<Vec<NetworkDevice>, String> {
    let all = devices(state)?;
    let stored = book(state)?;
    let memory = state.network.memory();
    Ok(all
        .into_iter()
        .map(|device| {
            let candidates: Vec<DeviceCandidate> = memory
                .lost
                .get(&device.role)
                .map(|l| l.candidates.iter().map(|c| c.shown.clone()).collect())
                .unwrap_or_default();
            NetworkDevice {
                role: device.role.name(),
                host: local_socket(device.role, &device.address).map(|s| s.ip().to_string()),
                id: known(&stored, device.role, &device.address).id,
                name: device.name,
                state: if !memory.lost.contains_key(&device.role) {
                    NetworkDeviceState::Ok
                } else if candidates.is_empty() {
                    NetworkDeviceState::Searching
                } else {
                    NetworkDeviceState::Choose
                },
                candidates,
            }
        })
        .collect())
}

/// Use the device found at `address` for `role`: a person looked at it and
/// says it is the right one. Same rights as a checkout, since the till may be
/// unable to sell until then; logged with who did it. Only an address the
/// search offers is taken (`network_device_gone` otherwise).
pub async fn do_use_network_device(
    state: &AppState,
    role: String,
    address: String,
) -> Result<Vec<NetworkDevice>, String> {
    let operator = access::operator(state, Access::Cashier)?;
    let gone = || errors::NETWORK_DEVICE_GONE.to_string();
    let role = Role::of_name(&role).ok_or_else(gone)?;
    let all = devices(state)?;
    let from = all
        .iter()
        .find(|d| d.role == role)
        .ok_or_else(gone)?
        .address
        .clone();
    let identity = state
        .network
        .memory()
        .lost
        .get(&role)
        .and_then(|l| l.candidates.iter().find(|c| c.shown.address == address))
        .map(|c| c.identity.clone())
        .ok_or_else(gone)?;
    let chosen = Move {
        role,
        from,
        to: address,
        identity,
    };
    if follow(state, with_shared(vec![chosen], &all), Some(&operator.insz))?.is_empty() {
        return Err(gone());
    }
    if role == Role::Fdm {
        let _ = fdm_monitor::do_fdm_check_now(state).await;
    }
    do_get_network_devices(state)
}

/// Look for the lost devices again at the quick pace.
pub fn do_search_network_devices(state: &AppState) -> Result<(), String> {
    access::operator(state, Access::Staff)?;
    for lost in state.network.memory().lost.values_mut() {
        lost.rounds = 0;
    }
    state.network.wake.notify_one();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(id: Option<&str>, certificate: Option<&str>) -> Identity {
        Identity {
            id: id.map(str::to_string),
            certificate: certificate.map(str::to_string),
        }
    }

    #[test]
    fn a_serial_number_counts_more_than_a_certificate() {
        let one = identity(Some("A"), Some("c"));
        assert_eq!(
            one.compare(&identity(Some("B"), Some("c"))),
            Likeness::Other
        );
        assert_eq!(one.compare(&identity(None, Some("c"))), Likeness::Same);
        assert_eq!(one.compare(&identity(None, Some("d"))), Likeness::Unknown);
        assert_eq!(one.compare(&Identity::default()), Likeness::Unknown);
    }

    #[test]
    fn an_address_keeps_its_port_and_its_writing() {
        let ip = Ipv4Addr::new(192, 168, 1, 77);
        for (role, from, to) in [
            (
                Role::Fdm,
                "https://192.168.1.20/graphql",
                "https://192.168.1.77/graphql",
            ),
            (Role::TicketPrinter, "192.168.1.30", "192.168.1.77"),
            (
                Role::TicketPrinter,
                "tcp://192.168.1.30:9100",
                "tcp://192.168.1.77:9100",
            ),
            (Role::PaymentTerminal, "10.0.0.4:4100", "192.168.1.77:4100"),
        ] {
            assert_eq!(at_host(role, from, ip).as_deref(), Some(to));
        }
    }

    #[test]
    fn a_name_or_a_public_address_is_left_alone() {
        for (role, address) in [
            (Role::Fdm, "https://fdm.example.com/graphql"),
            (Role::Fdm, "https://8.8.8.8/graphql"),
            (Role::TicketPrinter, "printer.lan:9100"),
            (Role::Scale, "scale:8234"),
        ] {
            assert_eq!(local_socket(role, address), None, "{address}");
        }
    }

    #[test]
    fn an_fdm_known_over_https_is_never_followed_to_http() {
        let mut fdm = mdns::AnnouncedFdm {
            id: "PIL01000001".into(),
            address: "192.168.1.77:443".parse().unwrap(),
            https: true,
            path: "/graphql".into(),
        };
        let from = "https://auto/graphql";
        assert_eq!(
            announced_url(from, &fdm).as_deref(),
            Some("https://192.168.1.77/graphql")
        );
        fdm.https = false;
        assert_eq!(announced_url(from, &fdm), None);
    }

    #[test]
    fn a_role_name_reads_back() {
        for role in [
            Role::Fdm,
            Role::TicketPrinter,
            Role::KitchenPrinter,
            Role::SlipPrinter(7),
            Role::PaymentTerminal,
            Role::Scale,
        ] {
            assert_eq!(Role::of_name(&role.name()), Some(role));
        }
        assert_eq!(Role::of_name("slip_printer:x"), None);
    }
}
