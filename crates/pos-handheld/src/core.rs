//! The state every call and background loop shares, and the session with the
//! till: pairing, login, menu, tables.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::Utc;
use pos_lan_types::{
    Ack, HardwareIdSource, LoginReply, LoginRequest, MenuReply, PairReply, PairRequest,
    PairingCode, PairingCodeError, StaffReply, StatusReply, TableOrderReply, TablesReply, codes,
};
use pos_softpos::ChargeState;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};
use tokio_util::sync::CancellationToken;

use crate::error::{HandheldError, SecretStore, local};
use crate::events::EventQueue;
use crate::store::{self, Store, TillRow};
use crate::till::{Endpoint, Names, Request, Till, Timings, Token};
use crate::types::{
    ClientEvent, DeviceInfo, Freshness, MenuView, Phase, SendView, StaffMember, StatusView,
    TableCard, TableView, TablesView, UserView,
};

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, Clone)]
pub(crate) struct Session {
    pub(crate) token: Token,
    user: UserView,
}

/// The table an order is on, learnt from the till's answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OrderPlace {
    pub(crate) table: i32,
    pub(crate) label: String,
}

/// The last table plan, with the time it was read.
#[derive(Serialize, Deserialize)]
struct KnownTables {
    at: String,
    reply: TablesReply,
}

pub(crate) struct Core {
    pub(crate) store: Store,
    secrets: Arc<dyn SecretStore>,
    info: DeviceInfo,
    pub(crate) timings: Timings,
    pub(crate) events: EventQueue,
    /// The paired till, `None` without a usable token.
    pub(crate) link: watch::Sender<Option<Arc<Till>>>,
    /// In memory only, like at the till.
    session: Mutex<Option<Session>>,
    pub(crate) menu: Mutex<Option<Arc<MenuReply>>>,
    /// The revision the till announced last; `None`: ask for the menu again.
    pub(crate) menu_rev: Mutex<Option<String>>,
    places: Mutex<HashMap<i64, OrderPlace>>,
    /// One send at a time per table.
    pub(crate) send_locks: Mutex<HashMap<i32, Arc<tokio::sync::Mutex<()>>>>,
    /// The last confirmed send per table, for a caller that waited for it.
    pub(crate) last_sent: Mutex<HashMap<i32, (String, SendView)>>,
    /// Pre-bills without an answer: the next try uses the same request.
    pub(crate) pre_bills: Mutex<HashMap<i64, (String, std::time::Instant)>>,
    /// One `payment_start` at a time.
    pub(crate) starting: tokio::sync::Mutex<()>,
    /// One result report at a time.
    pub(crate) reporting: tokio::sync::Mutex<()>,
    /// Payments whose recovery was launched by this process: their next
    /// answer is the recovery's.
    pub(crate) recovering: Mutex<HashSet<String>>,
    /// Claimed tickets that did not come out: the till may print them.
    pub(crate) releases: Mutex<HashSet<i64>>,
    /// One claim or release at a time, so that none overtakes the other.
    pub(crate) claiming: tokio::sync::Mutex<()>,
    pub(crate) wake_reports: Notify,
    pub(crate) wake_sends: Notify,
    /// A call got no answer: the long-poll may hang on a dead connection.
    pub(crate) check_link: Notify,
    pub(crate) closed: CancellationToken,
}

impl Core {
    pub(crate) fn open(
        store: Store,
        secrets: Arc<dyn SecretStore>,
        info: DeviceInfo,
        timings: Timings,
    ) -> Result<Self, HandheldError> {
        let (row, menu) = store.read(|db| {
            Ok((
                store::till(db)?,
                store::cached::<MenuReply>(db, store::MENU)?.map(|(_, menu)| Arc::new(menu)),
            ))
        })?;
        // A key store that fails now may answer at the next start: the row
        // stays, only this run is unpaired.
        let till = row.and_then(|row| {
            let token = secrets
                .open(row.sealed_token.clone())
                .map_err(|error| tracing::error!(%error, "the device token cannot be read"))
                .ok()
                .and_then(|plain| String::from_utf8(plain).ok())?;
            linked(&row, token, timings).ok()
        });
        Ok(Self {
            store,
            secrets,
            info,
            timings,
            events: EventQueue::default(),
            link: watch::Sender::new(till.map(Arc::new)),
            session: Mutex::default(),
            menu: Mutex::new(menu),
            menu_rev: Mutex::default(),
            places: Mutex::default(),
            send_locks: Mutex::default(),
            last_sent: Mutex::default(),
            pre_bills: Mutex::default(),
            starting: tokio::sync::Mutex::default(),
            reporting: tokio::sync::Mutex::default(),
            recovering: Mutex::default(),
            releases: Mutex::default(),
            claiming: tokio::sync::Mutex::default(),
            wake_reports: Notify::new(),
            wake_sends: Notify::new(),
            check_link: Notify::new(),
            closed: CancellationToken::new(),
        })
    }

    pub(crate) fn till(&self) -> Result<Arc<Till>, HandheldError> {
        self.link
            .borrow()
            .clone()
            .ok_or_else(|| HandheldError::local(local::NOT_PAIRED))
    }

    pub(crate) fn session(&self) -> Result<Session, HandheldError> {
        lock(&self.session)
            .clone()
            .ok_or_else(|| HandheldError::local(local::LOGIN_REQUIRED))
    }

    pub(crate) fn phase(&self) -> Phase {
        let Ok(till) = self.till() else {
            return Phase::Unpaired;
        };
        match self.session() {
            Ok(session) => Phase::LoggedIn { user: session.user },
            Err(_) => Phase::LoggedOut {
                till_name: till.names.till.clone(),
            },
        }
    }

    /// Ask the paired till. An ended session or a revoked device takes
    /// effect here, whatever the call was for.
    pub(crate) async fn call<T: DeserializeOwned>(
        &self,
        request: Request,
    ) -> Result<T, HandheldError> {
        let till = self.till()?;
        let session = if request.needs_user {
            Some(self.session()?.token)
        } else {
            None
        };
        let result = till.call(&request, session.as_ref()).await;
        if let Err(error) = &result {
            match error.code() {
                Some(codes::SESSION_EXPIRED) => {
                    if let Some(token) = &session {
                        self.end_session(token);
                    }
                }
                Some(codes::DEVICE_UNKNOWN) => self.unpaired(&till)?,
                _ if *error == HandheldError::Offline => self.check_link.notify_one(),
                _ => {}
            }
        }
        result
    }

    /// Unless somebody logged in meanwhile.
    fn end_session(&self, token: &Token) {
        let ended = lock(&self.session)
            .take_if(|session| session.token == *token)
            .is_some();
        if ended {
            self.events.push(ClientEvent::SessionExpired);
        }
    }

    /// The till does not know `till`'s token any more. The drafts and the
    /// payments stay.
    fn unpaired(&self, till: &Arc<Till>) -> Result<(), HandheldError> {
        let is_current = |link: &Option<Arc<Till>>| {
            link.as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, till))
        };
        if !is_current(&self.link.borrow()) {
            return Ok(());
        }
        tracing::warn!("this device is no longer paired");
        self.store.write(store::delete_till)?;
        self.link.send_replace(None);
        lock(&self.session).take();
        self.events.push(ClientEvent::Unpaired);
        Ok(())
    }

    /// Refuse to leave the till while it waits for a result of ours.
    fn check_payments_reported(&self) -> Result<(), HandheldError> {
        let rows = self.store.read(store::payments)?;
        let waits =
            |state: &ChargeState| !matches!(state, ChargeState::Reported(_) | ChargeState::Signed);
        if rows.iter().any(|row| waits(&row.state)) {
            return Err(HandheldError::local(local::PAYMENT_OPEN));
        }
        Ok(())
    }

    // ── Pairing ──

    pub(crate) async fn pair(
        &self,
        qr_text: String,
        typed_hardware_id: Option<String>,
    ) -> Result<(), HandheldError> {
        let code = PairingCode::decode(&qr_text).map_err(|error| {
            HandheldError::local(match error {
                PairingCodeError::Version(_) => local::QR_VERSION,
                _ => local::QR_INVALID,
            })
        })?;
        let (hardware_id, hardware_id_source) = match (&self.info.hardware_id, typed_hardware_id) {
            (Some(id), _) => (id.clone(), HardwareIdSource::Device),
            (None, Some(id)) => (id.trim().to_owned(), HardwareIdSource::Typed),
            (None, None) => return Err(HandheldError::refused(codes::HARDWARE_ID_INVALID)),
        };
        if !is_hardware_id(&hardware_id) {
            return Err(HandheldError::refused(codes::HARDWARE_ID_INVALID));
        }
        if self.till().is_ok() {
            // Paired: pairing again leaves the till.
            self.check_payments_reported()?;
        }
        let endpoint = Endpoint {
            addresses: code.addresses,
            port: code.port,
            fingerprint: code.fingerprint,
        };
        let names = Names {
            till: code.till_name,
            device: String::new(),
            hardware_id: hardware_id.clone(),
        };
        let unpaired = Till::new(&endpoint, None, names, self.timings)?;
        // The secret works once: find the right address before using it.
        if endpoint.addresses.len() > 1 {
            unpaired.locate().await.ok_or(HandheldError::Offline)?;
        }
        let request = Request::post(
            "/pair",
            &PairRequest {
                secret: code.secret,
                hardware_id: hardware_id.clone(),
                hardware_id_source,
                model: self.info.model.clone(),
                app_version: self.info.app_version.clone(),
            },
        )?;
        let reply: PairReply = unpaired.call(&request, None).await?;
        let sealed_token = self
            .secrets
            .seal(reply.device_token.clone().into_bytes())
            .map_err(|error| {
                tracing::error!(%error, "the device token cannot be sealed");
                HandheldError::local(local::STORAGE)
            })?;
        let row = TillRow {
            name: reply.till_name,
            endpoint: Endpoint {
                addresses: unpaired.addresses(),
                ..endpoint
            },
            device_id: reply.device_id,
            device_name: reply.device_name,
            hardware_id,
            sealed_token,
        };
        let till = linked(&row, reply.device_token, self.timings)?;
        self.store.write(|tx| store::save_till(tx, &row))?;
        self.forget_memory();
        self.link.send_replace(Some(Arc::new(till)));
        self.wake_reports.notify_one();
        tracing::info!(device = row.device_id, "paired");
        Ok(())
    }

    pub(crate) fn forget_till(&self) -> Result<(), HandheldError> {
        self.check_payments_reported()?;
        self.store.write(store::leave_till)?;
        self.link.send_replace(None);
        self.forget_memory();
        self.events.push(ClientEvent::Unpaired);
        Ok(())
    }

    fn forget_memory(&self) {
        lock(&self.session).take();
        lock(&self.menu).take();
        lock(&self.menu_rev).take();
        lock(&self.places).clear();
        lock(&self.last_sent).clear();
        lock(&self.pre_bills).clear();
    }

    // ── Session ──

    pub(crate) async fn status(&self) -> Result<StatusView, HandheldError> {
        let till = self.till()?;
        let reply: StatusReply = self.call(Request::get("/status")).await?;
        Ok(StatusView {
            till_name: reply.till_name,
            device_name: till.names.device.clone(),
            hardware_id: till.names.hardware_id.clone(),
            training: reply.training,
            fdm_connected: reply.fdm_connected,
            provider: reply.payment.provider.into(),
            accept_unvalidated: reply.payment.accept_unvalidated,
        })
    }

    pub(crate) async fn staff(&self) -> Result<Vec<StaffMember>, HandheldError> {
        let reply: StaffReply = self.call(Request::get("/staff")).await?;
        Ok(reply.staff.into_iter().map(StaffMember::from).collect())
    }

    pub(crate) async fn login(
        &self,
        staff_id: String,
        pin: String,
    ) -> Result<UserView, HandheldError> {
        let till = self.till()?;
        let request = Request::post("/login", &LoginRequest { staff_id, pin })?;
        let reply: LoginReply = self.call(request).await?;
        let user = UserView {
            name: reply.name,
            role: reply.role.into(),
            can_charge: reply.can_charge,
            idle_lock_seconds: reply.idle_lock_seconds,
        };
        // Unpaired or paired elsewhere while waiting: the token is worthless.
        if !Arc::ptr_eq(&self.till()?, &till) {
            return Err(HandheldError::local(local::LOGIN_REQUIRED));
        }
        *lock(&self.session) = Some(Session {
            token: Token::new(reply.session_token),
            user: user.clone(),
        });
        self.wake_sends.notify_one();
        Ok(user)
    }

    /// End the session on this device.
    pub(crate) fn logout(&self) -> Option<Session> {
        lock(&self.session).take()
    }

    /// Tell the till that `session` ended.
    pub(crate) async fn tell_logout(&self, session: Option<Session>) {
        if let (Some(session), Ok(till)) = (session, self.till())
            && let Ok(request) = Request::post("/logout", &Ack {})
            && let Err(error) = till.call::<Ack>(&request, Some(&session.token)).await
        {
            // Harmless: the token is gone from this device.
            tracing::info!(%error, "logout not confirmed");
        }
    }

    // ── Menu ──

    pub(crate) async fn menu(&self) -> Result<MenuView, HandheldError> {
        let known = lock(&self.menu).clone();
        let view = |menu: &MenuReply, freshness| MenuView::new(menu.clone(), freshness);
        if let Some(menu) = &known {
            let announced = lock(&self.menu_rev).clone();
            if announced.as_deref() == Some(menu.menu_rev.as_str()) {
                return Ok(view(menu, Freshness::Fresh));
            }
        }
        match self
            .call::<MenuReply>(Request::get("/menu").by_user())
            .await
        {
            Ok(menu) => {
                self.store
                    .write(|tx| store::save_cache(tx, store::MENU, &menu.menu_rev, &menu))?;
                *lock(&self.menu_rev) = Some(menu.menu_rev.clone());
                *lock(&self.menu) = Some(Arc::new(menu.clone()));
                Ok(MenuView::new(menu, Freshness::Fresh))
            }
            Err(error) => match (&error, known) {
                (HandheldError::Offline, Some(menu)) => Ok(view(&menu, Freshness::Stale)),
                _ => Err(error),
            },
        }
    }

    // ── Tables ──

    fn draft_counts(&self) -> Result<HashMap<i32, u32>, HandheldError> {
        let drafts = self.store.read(store::drafts)?;
        Ok(drafts.iter().map(|d| (d.table, d.articles())).collect())
    }

    fn known_tables(&self) -> Result<Option<KnownTables>, HandheldError> {
        self.store
            .read(|db| Ok(store::cached(db, store::TABLES)?.map(|(_, known)| known)))
    }

    async fn fetch_tables(&self) -> Result<TablesReply, HandheldError> {
        let reply: TablesReply = self.call(Request::get("/tables").by_user()).await?;
        {
            let mut places = lock(&self.places);
            for card in &reply.tables {
                if let Some(order_id) = card.order_id {
                    places.insert(
                        order_id,
                        OrderPlace {
                            table: card.number,
                            label: card.label.clone(),
                        },
                    );
                }
            }
        }
        let known = KnownTables {
            at: store::timestamp(Utc::now()),
            reply: reply.clone(),
        };
        self.store
            .write(|tx| store::save_cache(tx, store::TABLES, &reply.tables_rev, &known))?;
        Ok(reply)
    }

    pub(crate) async fn tables(&self) -> Result<TablesView, HandheldError> {
        let (reply, stale_since) = match self.fetch_tables().await {
            Ok(reply) => (reply, None),
            Err(HandheldError::Offline) => {
                let known = self.known_tables()?.ok_or(HandheldError::Offline)?;
                (known.reply, Some(known.at))
            }
            Err(error) => return Err(error),
        };
        Ok(TablesView::new(reply, &self.draft_counts()?, stale_since))
    }

    pub(crate) async fn table_order(&self, table: i32) -> Result<TableOrderReply, HandheldError> {
        let request = Request::get(format!("/tables/{table}/order")).by_user();
        let reply: TableOrderReply = self.call(request).await?;
        if let Some(order) = &reply.order {
            self.remember_place(order.order_id, order.table_number, &order.label);
        }
        Ok(reply)
    }

    pub(crate) async fn table(&self, number: i32) -> Result<TableView, HandheldError> {
        let (card, order, stale) = match self.table_order(number).await {
            Ok(reply) => (reply.table, reply.order, false),
            Err(HandheldError::Offline) => {
                let card = self
                    .known_tables()?
                    .and_then(|k| k.reply.tables.into_iter().find(|t| t.number == number))
                    .ok_or(HandheldError::Offline)?;
                (card, None, true)
            }
            Err(error) => return Err(error),
        };
        let draft = self.store.read(|db| store::draft(db, number))?;
        let payment = self
            .open_payments()?
            .into_iter()
            .rev()
            .find(|payment| payment.table == number);
        let sent_cents = order
            .as_ref()
            .map_or(card.total_cents, |order| order.total_cents);
        let articles = draft.articles();
        let draft = self.draft_view(draft);
        Ok(TableView {
            card: TableCard::new(card, articles),
            order: order.map(Into::into),
            table_estimate_cents: sent_cents.saturating_add(draft.estimate_cents),
            draft,
            payment,
            stale,
        })
    }

    pub(crate) fn remember_place(&self, order_id: i64, table: i32, label: &str) {
        let place = OrderPlace {
            table,
            label: label.to_owned(),
        };
        lock(&self.places).insert(order_id, place);
    }

    /// The table of an order, asked from the till when it was never seen.
    pub(crate) async fn place(&self, order_id: i64) -> Result<OrderPlace, HandheldError> {
        let known = lock(&self.places).get(&order_id).cloned();
        if let Some(place) = known {
            return Ok(place);
        }
        self.fetch_tables().await?;
        lock(&self.places)
            .get(&order_id)
            .cloned()
            .ok_or_else(|| HandheldError::refused("order_not_open"))
    }
}

fn linked(row: &TillRow, token: String, timings: Timings) -> Result<Till, HandheldError> {
    let names = Names {
        till: row.name.clone(),
        device: row.device_name.clone(),
        hardware_id: row.hardware_id.clone(),
    };
    Till::new(&row.endpoint, Some(Token::new(token)), names, timings)
}

/// `[A-Za-z0-9._:-]{4,64}`: it becomes the fiscal deviceId.
fn is_hardware_id(text: &str) -> bool {
    (4..=64).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
}
