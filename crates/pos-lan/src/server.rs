//! The running server: the port, TLS and its connections.

use std::convert::Infallible;
use std::io;
use std::net::{IpAddr, SocketAddr, TcpListener};
use std::sync::{Arc, Weak};
use std::time::Duration;

use axum_server::accept::NoDelayAcceptor;
use axum_server::tls_rustls::{RustlsAcceptor, RustlsConfig};
use hyper_util::rt::{TokioExecutor, TokioTimer};
use hyper_util::server::conn::auto::Builder;
use pos_engine::Engine;
use rustls::ServerConfig;
use rustls::crypto::aws_lc_rs;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::changes::{self, Changes};
use crate::identity::{self, Identity, IdentityError};
use crate::limits::{Connections, Rate};
use crate::routes::{self, Hub};

/// How long a client may take for the TLS handshake.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a client may take for the headers. It is also how long an idle
/// connection stays open: longer than the 20 s the handheld keeps one, so
/// that the till rarely closes a connection a request is on its way in.
const HEADER_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the requests being answered may still take when the server stops.
/// The work itself goes on: only the answer is lost.
const STOP_WITHIN: Duration = Duration::from_secs(3);

/// Requests per second of a paired device, and of an address: there, several
/// devices may share one.
const DEVICE_RATE: f64 = 20.0;
const ADDRESS_RATE: f64 = 60.0;

#[derive(Debug, thiserror::Error)]
pub(crate) enum StartError {
    #[error("port {0}: {1}")]
    Port(SocketAddr, io::Error),
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error("TLS: {0}")]
    Tls(#[from] rustls::Error),
    #[error("till database: {0}")]
    Database(#[from] rusqlite::Error),
}

pub(crate) struct Server {
    pub(crate) address: SocketAddr,
    pub(crate) fingerprint: String,
    stopping: CancellationToken,
    task: JoinHandle<()>,
}

impl Server {
    /// Listen on `address` (port 0: any free one). Blocks: files and keys.
    /// Call it inside the runtime the server is to run on.
    pub(crate) fn start(
        engine: &Arc<Engine>,
        address: SocketAddr,
        poll_hold: Duration,
    ) -> Result<Self, StartError> {
        let identity = identity::load_or_make(&engine.paths.data_dir)?;
        let fingerprint = identity.fingerprint();
        let tls = tls_config(identity)?;
        let reader = changes::open_reader(engine)?;
        let port = |error| StartError::Port(address, error);
        let listener = TcpListener::bind(address).map_err(port)?;
        let address = listener.local_addr().map_err(port)?;

        let stopping = engine.shutdown_token.child_token();
        let engine = Arc::downgrade(engine);
        let changes = Arc::new(Changes::new(poll_hold, stopping.clone()));
        tokio::spawn(Arc::clone(&changes).watch(Weak::clone(&engine), reader));
        let hub = Arc::new(Hub {
            engine,
            changes,
            by_address: Rate::new(ADDRESS_RATE, ADDRESS_RATE),
            by_device: Rate::new(DEVICE_RATE, DEVICE_RATE),
        });
        let task = tokio::spawn(serve(listener, tls, hub, stopping.clone()));
        tracing::info!(%address, "handheld server listening");
        Ok(Self {
            address,
            fingerprint,
            stopping,
            task,
        })
    }

    pub(crate) fn is_running(&self) -> bool {
        !self.stopping.is_cancelled() && !self.task.is_finished()
    }

    /// Stop listening and end the connections. The port is free afterwards.
    pub(crate) async fn stop(self) {
        self.stopping.cancel();
        if let Err(error) = self.task.await {
            tracing::error!(%error, "handheld server");
        }
    }
}

/// TLS 1.3 only, with the one certificate the handhelds pin.
fn tls_config(identity: Identity) -> Result<ServerConfig, rustls::Error> {
    let provider = Arc::new(aws_lc_rs::default_provider());
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(vec![identity.certificate], identity.key)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    // Each connection proves the key again: the client resumes none.
    config.send_tls13_tickets = 0;
    Ok(config)
}

async fn serve(
    listener: TcpListener,
    tls: ServerConfig,
    hub: Arc<Hub>,
    stopping: CancellationToken,
) {
    let acceptor = RustlsAcceptor::new(RustlsConfig::from_config(Arc::new(tls)))
        .handshake_timeout(HANDSHAKE_TIMEOUT)
        .acceptor(NoDelayAcceptor::new());
    let handle = axum_server::Handle::new();
    let mut server = axum_server::from_tcp(listener)
        .acceptor(acceptor)
        .handle(handle.clone());
    let http = server.http_builder();
    *http = Builder::new(TokioExecutor::new()).http1_only();
    http.http1()
        .timer(TokioTimer::new())
        .header_read_timeout(HEADER_TIMEOUT);

    let connections = Connections::default();
    // Refused here, a connection is closed before its handshake.
    let connect = tower::service_fn(move |peer: SocketAddr| {
        let service = connections
            .take(peer.ip())
            .map(|slot| routes::service(Arc::clone(&hub), peer.ip(), slot));
        async move { service.ok_or(TooMany) }
    });
    let stop = async {
        stopping.cancelled().await;
        handle.graceful_shutdown(Some(STOP_WITHIN));
        std::future::pending::<Infallible>().await
    };
    tokio::select! {
        ended = server.serve(connect) => match ended {
            Ok(()) => tracing::info!("handheld server stopped"),
            Err(error) => tracing::error!(%error, "handheld server ended"),
        },
        never = stop => match never {},
    }
}

/// The client has, or all have, too many connections.
#[derive(Debug, thiserror::Error)]
#[error("too many connections")]
struct TooMany;

/// Where to listen for the handhelds of the whole network.
pub(crate) const EVERYWHERE: IpAddr = IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED);
