//! One request: limits, protocol, who asks, and which function answers.
//!
//! The order is the contract: address limit, protocol version, route, device,
//! device limit, user, body. Nothing of a stranger's request is read before
//! its token is known, `/pair` excepted.

use std::net::IpAddr;
use std::sync::{Arc, Weak};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{FromRequest, Query, Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use pos_engine::Engine;
use pos_engine::commands::handheld::{self, Caller};
use pos_lan_types::{
    ErrorBody, HEADER_PROTO, HEADER_SESSION, LoginRequest, MAX_BODY_BYTES, PROTOCOL, codes,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::changes::{Changes, Known};
use crate::limits::{Rate, Slot};

/// How long a client may take to send a body.
const BODY_TIMEOUT: Duration = Duration::from_secs(10);

/// What every connection shares.
pub(crate) struct Hub {
    pub(crate) engine: Weak<Engine>,
    pub(crate) changes: Arc<Changes>,
    pub(crate) by_address: Rate<IpAddr>,
    pub(crate) by_device: Rate<i64>,
}

#[derive(Clone)]
struct Connection {
    hub: Arc<Hub>,
    peer: IpAddr,
    /// Frees the place of the connection when it ends.
    _slot: Arc<Slot>,
}

/// The service of one connection.
pub(crate) fn service(hub: Arc<Hub>, peer: IpAddr, slot: Slot) -> Router {
    Router::new()
        .fallback(answer)
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(Connection {
            hub,
            peer,
            _slot: Arc::new(slot),
        })
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Route {
    Pair,
    Status,
    Staff,
    Login,
    Logout,
    Changes,
    Menu,
    Tables,
    TableOrder(i32),
    Send,
    Request(String),
    PreBill(i64),
    Intent,
    Payment(String),
    PaymentResult(String),
    TicketClaim(i64),
    TicketRelease(i64),
    TicketPrinted(i64),
}

impl Route {
    fn of(method: &Method, path: &str) -> Option<Self> {
        let parts: Vec<&str> = path.strip_prefix("/v1/")?.split('/').collect();
        let get = method == Method::GET;
        let post = method == Method::POST;
        Some(match *parts.as_slice() {
            ["pair"] if post => Self::Pair,
            ["status"] if get => Self::Status,
            ["staff"] if get => Self::Staff,
            ["login"] if post => Self::Login,
            ["logout"] if post => Self::Logout,
            ["changes"] if get => Self::Changes,
            ["menu"] if get => Self::Menu,
            ["tables"] if get => Self::Tables,
            ["tables", table, "order"] if get => Self::TableOrder(table.parse().ok()?),
            ["orders", "send"] if post => Self::Send,
            ["requests", id] if get => Self::Request(id.to_owned()),
            ["orders", id, "pre-bill"] if post => Self::PreBill(id.parse().ok()?),
            ["payments"] if post => Self::Intent,
            ["payments", reference] if get => Self::Payment(reference.to_owned()),
            ["payments", reference, "result"] if post => Self::PaymentResult(reference.to_owned()),
            ["tickets", id, "claim"] if post => Self::TicketClaim(id.parse().ok()?),
            ["tickets", id, "release"] if post => Self::TicketRelease(id.parse().ok()?),
            ["tickets", id, "printed"] if post => Self::TicketPrinted(id.parse().ok()?),
            _ => return None,
        })
    }

    fn needs_user(&self) -> bool {
        match self {
            Self::Logout
            | Self::Menu
            | Self::Tables
            | Self::TableOrder(_)
            | Self::Send
            | Self::PreBill(_)
            | Self::Intent => true,
            Self::Pair
            | Self::Status
            | Self::Staff
            | Self::Login
            | Self::Changes
            | Self::Request(_)
            | Self::Payment(_)
            // No user on purpose: after a restart of the till the result
            // must still arrive.
            | Self::PaymentResult(_)
            | Self::TicketClaim(_)
            | Self::TicketRelease(_)
            | Self::TicketPrinted(_) => false,
        }
    }
}

type Reply = Result<Response, ErrorBody>;

fn refused(code: &str) -> ErrorBody {
    ErrorBody::new(code)
}

/// An error of this server: logged here, `internal` for the client.
pub(crate) fn internal(error: impl std::fmt::Display) -> ErrorBody {
    tracing::error!(%error, "handheld request failed");
    refused(codes::INTERNAL)
}

fn json(reply: impl Serialize) -> Response {
    Json(reply).into_response()
}

async fn answer(State(connection): State<Connection>, request: Request) -> Response {
    match handle(connection, request).await {
        Ok(response) => response,
        Err(body) => (status(&body.code), Json(body)).into_response(),
    }
}

fn status(code: &str) -> StatusCode {
    let known = codes::http_status(code).unwrap_or(match code {
        codes::FDM => 503,
        "forbidden" => 403,
        text if text.starts_with("pin_") => 403,
        _ => 409,
    });
    StatusCode::from_u16(known).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
}

async fn handle(Connection { hub, peer, .. }: Connection, request: Request) -> Reply {
    if !hub.by_address.allows(peer) {
        return Err(refused(codes::RATE_LIMITED));
    }
    let proto = text(request.headers(), HEADER_PROTO);
    if proto.and_then(|p| p.parse().ok()) != Some(PROTOCOL) {
        return Err(refused(codes::PROTOCOL_UNSUPPORTED));
    }
    let route = Route::of(request.method(), request.uri().path())
        .ok_or_else(|| refused(codes::NOT_FOUND))?;
    let engine = hub
        .engine
        .upgrade()
        .ok_or_else(|| internal("the till is closing"))?;
    if route == Route::Pair {
        let body = body(request).await?;
        return blocking(engine, move |e| handheld::pair(e, &body))
            .await
            .map(json);
    }

    let token = text(request.headers(), header::AUTHORIZATION.as_str())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or_else(|| refused(codes::DEVICE_UNKNOWN))?
        .to_owned();
    let session = text(request.headers(), HEADER_SESSION).map(str::to_owned);
    let authenticate =
        move |engine: &Engine| handheld::authenticate(engine, &token, session.as_deref());
    let caller = blocking(Arc::clone(&engine), authenticate.clone()).await?;
    if !hub.by_device.allows(caller.device_id()) {
        return Err(refused(codes::RATE_LIMITED));
    }
    if route.needs_user() && !caller.logged_in() {
        return Err(refused(codes::SESSION_EXPIRED));
    }
    if route == Route::Changes {
        let Query(known) =
            Query::<Known>::try_from_uri(request.uri()).map_err(|_| refused(codes::BAD_REQUEST))?;
        drop(engine);
        let reply = hub
            .changes
            .poll(Weak::clone(&hub.engine), caller, known, authenticate);
        return reply.await.map(json);
    }
    dispatch(engine, caller, route, request).await
}

/// The routes with nothing of their own. Each write runs in a task: when the
/// client is gone the signature still ends, and its slip prints.
async fn dispatch(engine: Arc<Engine>, caller: Caller, route: Route, request: Request) -> Reply {
    match route {
        Route::Status => handheld::status(&engine, &caller).await.map(json),
        Route::Staff => read(engine, move |e| handheld::staff(e, &caller)).await,
        Route::Logout => read(engine, move |e| handheld::logout(e, &caller)).await,
        Route::Menu => read(engine, move |e| handheld::menu(e, &caller)).await,
        Route::Tables => read(engine, move |e| handheld::tables(e, &caller)).await,
        Route::TableOrder(table) => {
            read(engine, move |e| handheld::table_order(e, &caller, table)).await
        }
        Route::Request(id) => {
            read(engine, move |e| handheld::request_status(e, &caller, &id)).await
        }
        Route::Payment(reference) => {
            read(engine, move |e| handheld::payment(e, &caller, &reference)).await
        }
        Route::TicketClaim(event) => {
            read(engine, move |e| handheld::claim_ticket(e, &caller, event)).await
        }
        Route::TicketRelease(event) => {
            read(engine, move |e| handheld::release_ticket(e, &caller, event)).await
        }
        Route::TicketPrinted(event) => {
            let body = body(request).await?;
            read(engine, move |e| {
                handheld::ticket_printed(e, &caller, event, &body)
            })
            .await
        }
        Route::Login => {
            let body = body(request).await?;
            write(login(engine, caller, body)).await
        }
        Route::Send => {
            let body = body(request).await?;
            write(async move { handheld::send_order(&engine, &caller, &body).await }).await
        }
        Route::PreBill(order) => {
            let body = body(request).await?;
            write(async move { handheld::pre_bill(&engine, &caller, order, &body).await }).await
        }
        Route::Intent => {
            let body = body(request).await?;
            write(async move { handheld::payment_intent(&engine, &caller, &body).await }).await
        }
        Route::PaymentResult(reference) => {
            let body = body(request).await?;
            write(
                async move { handheld::payment_result(&engine, &caller, &reference, &body).await },
            )
            .await
        }
        Route::Pair | Route::Changes => Err(internal("route already answered")),
    }
}

async fn login(
    engine: Arc<Engine>,
    caller: Caller,
    request: LoginRequest,
) -> Result<pos_lan_types::LoginReply, ErrorBody> {
    let reply = blocking(Arc::clone(&engine), move |e| {
        handheld::login(e, &caller, &request)
    })
    .await?;
    // The waiter does not wait for the FDM to sign the clock-in.
    tokio::spawn(async move { handheld::sign_clock_ins(&engine).await });
    Ok(reply)
}

/// Database and PIN hash work, off the async workers.
pub(crate) async fn blocking<T: Send + 'static>(
    engine: Arc<Engine>,
    work: impl FnOnce(&Engine) -> Result<T, ErrorBody> + Send + 'static,
) -> Result<T, ErrorBody> {
    tokio::task::spawn_blocking(move || work(&engine))
        .await
        .map_err(internal)?
}

async fn read<T: Serialize + Send + 'static>(
    engine: Arc<Engine>,
    work: impl FnOnce(&Engine) -> Result<T, ErrorBody> + Send + 'static,
) -> Reply {
    blocking(engine, work).await.map(json)
}

async fn write<T: Serialize + Send + 'static>(
    work: impl Future<Output = Result<T, ErrorBody>> + Send + 'static,
) -> Reply {
    tokio::spawn(work).await.map_err(internal)?.map(json)
}

fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

/// The JSON body. What it says is never logged: it can hold a PIN.
async fn body<T: DeserializeOwned>(request: Request) -> Result<T, ErrorBody> {
    let bad = || refused(codes::BAD_REQUEST);
    let is_json = text(request.headers(), header::CONTENT_TYPE.as_str())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"));
    if !is_json {
        return Err(bad());
    }
    let bytes = tokio::time::timeout(BODY_TIMEOUT, Bytes::from_request(request, &()))
        .await
        .map_err(|_| bad())?
        .map_err(|rejection| {
            if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
                refused(codes::TOO_LARGE)
            } else {
                bad()
            }
        })?;
    serde_json::from_slice(&bytes).map_err(|error| {
        // The position only: the text of the error can quote the value.
        tracing::warn!(
            line = error.line(),
            column = error.column(),
            "handheld request not understood"
        );
        bad()
    })
}
