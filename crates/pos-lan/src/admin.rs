//! What the shell of the till holds: the server while the handhelds are
//! switched on, and the actions of the settings page.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use pos_engine::Engine;
use pos_engine::commands::errors;
use pos_engine::commands::handheld::{self, AdminStatus, OpenPayment};
use pos_lan_types::{PROTOCOL, PairingCode};
use tokio::sync::Mutex;

use crate::addresses;
use crate::server::{EVERYWHERE, Server};

/// How the server listens. The defaults are the product's; tests change them.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub address: IpAddr,
    /// Instead of the port of the settings. 0: any free one.
    pub port: Option<u16>,
    /// How long a poll without news is held.
    pub poll_hold: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            address: EVERYWHERE,
            port: None,
            poll_hold: Duration::from_secs(25),
        }
    }
}

/// The settings page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub admin: AdminStatus,
    /// `192.168.1.20:8743`: where the handhelds find the till. `None` when
    /// switched off, or when the server or the network does not work.
    pub listening: Option<String>,
}

/// A pairing code to show on the till.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingView {
    /// The text of the QR code. It holds the secret.
    pub qr_text: String,
    /// RFC 3339, UTC.
    pub expires_at: String,
    pub device_name: String,
}

impl std::fmt::Debug for PairingView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingView")
            .field("qr_text", &"***")
            .field("expires_at", &self.expires_at)
            .field("device_name", &self.device_name)
            .finish()
    }
}

/// The handhelds of one till. Every call that is not
/// [`Handhelds::start_if_enabled`] needs a manager logged in at the till; an
/// `Err` is an engine code. Call them on the runtime the server runs on.
#[derive(Default)]
pub struct Handhelds {
    options: Options,
    /// Locked for a whole start or stop.
    server: Mutex<Option<Server>>,
}

impl std::fmt::Debug for Handhelds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Handhelds").finish_non_exhaustive()
    }
}

impl Handhelds {
    pub fn new(options: Options) -> Self {
        Self {
            options,
            server: Mutex::default(),
        }
    }

    /// Once the engine is open: listen if the handhelds are switched on.
    /// Nobody is logged in yet, so the devices are not listed.
    pub async fn start_if_enabled(&self, engine: &Arc<Engine>) -> Result<Status, String> {
        let settings = blocking(engine, |engine| handheld::settings(engine)).await?;
        let admin = AdminStatus {
            settings,
            simulator_build: cfg!(feature = "simulator"),
            devices: Vec::new(),
            open_payments: 0,
        };
        self.reconciled(engine, admin).await
    }

    /// Also starts a server that could not start before (the port was taken).
    pub async fn status(&self, engine: &Arc<Engine>) -> Result<Status, String> {
        let admin = blocking(engine, |engine| handheld::status_for_admin(engine)).await?;
        self.reconciled(engine, admin).await
    }

    /// Off is refused with `handheld_payment_open` or `handheld_sign_pending`.
    /// Once off, the port is free and every connection closed.
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "the position of a switch, as the settings page has it"
    )]
    pub async fn set_enabled(&self, engine: &Arc<Engine>, enabled: bool) -> Result<Status, String> {
        let admin = blocking(engine, move |e| handheld::set_enabled(e, enabled)).await?;
        self.reconciled(engine, admin).await
    }

    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "a checkbox of the settings page"
    )]
    pub async fn set_provider(
        &self,
        engine: &Arc<Engine>,
        provider: String,
        accept_unvalidated: bool,
    ) -> Result<Status, String> {
        let admin = blocking(engine, move |e| {
            handheld::set_provider(e, &provider, accept_unvalidated)
        })
        .await?;
        self.reconciled(engine, admin).await
    }

    /// The token of the device is dead at once; its long poll ends.
    pub async fn revoke(&self, engine: &Arc<Engine>, device_id: i64) -> Result<Status, String> {
        let admin = blocking(engine, move |e| handheld::revoke(e, device_id)).await?;
        self.reconciled(engine, admin).await
    }

    /// The QR code for one new device, valid 5 minutes. `internal` text when
    /// the till has no network: the page shows `listening` as `None` then.
    pub async fn begin_pairing(
        &self,
        engine: &Arc<Engine>,
        device_name: String,
    ) -> Result<PairingView, String> {
        let started = blocking(engine, move |e| handheld::begin_pairing(e, &device_name)).await?;
        let till_name = {
            let config = engine.config.lock().map_err(errors::internal)?;
            config.restaurant_name.clone()
        };
        let mut slot = self.server.lock().await;
        self.reconcile(engine, &mut slot).await?;
        let server = slot.as_ref().ok_or("the handheld server is not running")?;
        let addresses = addresses::reachable(server.address.ip());
        if addresses.is_empty() {
            return Err("the till has no network address".into());
        }
        let code = PairingCode {
            v: PROTOCOL,
            addresses: addresses.iter().map(ToString::to_string).collect(),
            port: server.address.port(),
            fingerprint: server.fingerprint.clone(),
            secret: started.secret,
            till_name,
        };
        Ok(PairingView {
            qr_text: code.encode(),
            expires_at: started.expires_at,
            device_name: started.device_name,
        })
    }

    pub async fn cancel_pairing(&self, engine: &Arc<Engine>) -> Result<(), String> {
        blocking(engine, |engine| handheld::cancel_pairing(engine)).await
    }

    /// The payments of the handhelds a person has to look at.
    pub async fn open_payments(&self, engine: &Arc<Engine>) -> Result<Vec<OpenPayment>, String> {
        blocking(engine, |engine| handheld::open_payments(engine)).await
    }

    pub async fn acknowledge_conflict(
        &self,
        engine: &Arc<Engine>,
        payment_id: i64,
        pin: String,
    ) -> Result<(), String> {
        blocking(engine, move |e| {
            handheld::acknowledge_conflict(e, payment_id, &pin)
        })
        .await
    }

    /// Stop listening, whatever the setting says. The engine's own shutdown
    /// ends the server too.
    pub async fn stop(&self) {
        if let Some(server) = self.server.lock().await.take() {
            server.stop().await;
        }
    }

    async fn reconciled(&self, engine: &Arc<Engine>, admin: AdminStatus) -> Result<Status, String> {
        let mut slot = self.server.lock().await;
        self.reconcile(engine, &mut slot).await?;
        let listening = slot.as_ref().and_then(|server| {
            let ip = *addresses::reachable(server.address.ip()).first()?;
            Some(SocketAddr::new(ip.into(), server.address.port()).to_string())
        });
        Ok(Status { admin, listening })
    }

    /// Start or stop the server, as the setting stored now says. A start that
    /// fails is logged and leaves no server: the till works on.
    async fn reconcile(
        &self,
        engine: &Arc<Engine>,
        slot: &mut Option<Server>,
    ) -> Result<(), String> {
        let settings = blocking(engine, |engine| handheld::settings(engine)).await?;
        let wanted = settings.enabled && !engine.shutdown_token.is_cancelled();
        if wanted && slot.as_ref().is_some_and(Server::is_running) {
            return Ok(());
        }
        if let Some(server) = slot.take() {
            server.stop().await;
        }
        if wanted {
            let port = self.options.port.unwrap_or(settings.port);
            let address = SocketAddr::new(self.options.address, port);
            let hold = self.options.poll_hold;
            let engine = Arc::clone(engine);
            let started =
                tokio::task::spawn_blocking(move || Server::start(&engine, address, hold))
                    .await
                    .map_err(errors::internal)?;
            *slot = started
                .map_err(|error| tracing::error!(%error, "handheld server not started"))
                .ok();
        }
        Ok(())
    }
}

async fn blocking<T: Send + 'static>(
    engine: &Arc<Engine>,
    work: impl FnOnce(&Engine) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let engine = Arc::clone(engine);
    tokio::task::spawn_blocking(move || work(&engine))
        .await
        .map_err(errors::internal)?
}
