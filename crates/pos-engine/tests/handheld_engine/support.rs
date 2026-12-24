//! A till with one or two paired handhelds, that can be stopped and started.

use std::sync::Arc;

use pos_core::config::PosConfig;
use pos_core::user::{User, UserRole};
use pos_engine::commands::handheld;
use pos_engine::commands::handheld::Caller;
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};
use pos_engine::engine::{ConfigSource, Engine, EngineConfig, EnginePaths, EngineTimers};
use pos_engine_testkit::{LossyFdm, TestApp};
use pos_lan_types::{
    CardResult, CardType, ErrorBody, HardwareIdSource, IntentReply, IntentRequest, LoginRequest,
    NewLine, PairRequest, PaymentReply, PreBillReply, PreBillRequest, ResultRequest, SaleState,
    SendReply, SendRequest,
};
use serde_json::Value;

pub(crate) const MANAGER: &str = "12345678958";
pub(crate) const CASHIER: &str = "85010100115";
pub(crate) const APPRENTICE: &str = "90010100123";
/// Never logged in, no PIN.
pub(crate) const NO_PIN: &str = "95010100131";
pub(crate) const PIN: &str = "4711";
pub(crate) const HARDWARE: &str = "V3H-SN:0001";

pub(crate) const SAKE: i64 = 1; // 6,50
pub(crate) const MAKI: i64 = 2; // 12,02
pub(crate) const RAMEN: i64 = 3; // 9,00, options 1 (free) and 2 (1,50), one at least
pub(crate) const BOWL: i64 = 4; // by weight
pub(crate) const FREE_PRICE: i64 = 5;

pub(crate) struct Till {
    dir: tempfile::TempDir,
    engine: Option<Arc<Engine>>,
    config: PosConfig,
    pub(crate) fdm: LossyFdm,
}

/// A paired handheld: its tokens survive a restart of the till.
#[derive(Clone)]
pub(crate) struct Handheld {
    pub(crate) id: i64,
    pub(crate) token: String,
    pub(crate) session: Option<String>,
}

pub(crate) fn uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub(crate) fn line(product_id: i64, quantity: i32) -> NewLine {
    NewLine {
        product_id,
        quantity,
        option_ids: Vec::new(),
        note: None,
    }
}

pub(crate) fn approved(amount_cents: i64) -> CardResult {
    CardResult::Approved {
        amount_cents,
        card_type: CardType::Debit,
        brand: Some("bancontact".into()),
        provider_reference: Some("WL-1".into()),
        authorisation_code: Some("A1".into()),
        masked_pan: Some("**** **** **** 1234".into()),
    }
}

pub(crate) fn code<T: std::fmt::Debug>(result: Result<T, ErrorBody>) -> String {
    result.expect_err("refused").to_string()
}

impl Till {
    /// Switched on, a staff of four, a menu, no provider.
    pub(crate) async fn new() -> Self {
        // The engine's log goes with the output of a failed test.
        let _ = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_test_writer()
            .try_init();
        let fdm = LossyFdm::start().await;
        let mut config = TestApp::new().await.state.config.lock().unwrap().clone();
        config.fdm_url.clone_from(&fdm.url);
        let mut till = Self {
            dir: tempfile::tempdir().unwrap(),
            engine: None,
            config,
            fdm,
        };
        till.start();
        till.seed();
        till.at_till(MANAGER);
        handheld::set_enabled(&till, true).unwrap();
        till.lock_till();
        till
    }

    /// With a card provider, a handheld and its cashier.
    pub(crate) async fn charging() -> (Self, Handheld) {
        let till = Self::new().await;
        till.at_till(MANAGER);
        handheld::set_provider(&till, "worldline_tap", true).unwrap();
        till.lock_till();
        let handheld = till.handheld(HARDWARE, CASHIER);
        (till, handheld)
    }

    pub(crate) fn start(&mut self) {
        let engine = Engine::open(EngineConfig {
            paths: EnginePaths::under(self.dir.path().to_path_buf()),
            config: ConfigSource::DevelopmentDefaults,
            events: Arc::new(pos_engine::events::NullSink),
            timers: EngineTimers::default(),
            identity: pos_engine::SoftwareIdentity::new("pili-pos/1.0.0").unwrap(),
            http_tls: pos_engine::HttpTls::Platform,
            device_id_override: None,
            support_program: None,
            allow_newer_db: false,
        })
        .expect("open the engine");
        *engine.config.lock().unwrap() = self.config.clone();
        self.engine = Some(Arc::new(engine));
    }

    /// The till stops, whatever it was doing, and starts again.
    pub(crate) fn crash(&mut self) {
        let engine =
            Arc::try_unwrap(self.engine.take().unwrap()).expect("a task still holds the engine");
        drop(engine);
        self.start();
    }

    pub(crate) fn engine(&self) -> Arc<Engine> {
        Arc::clone(self.engine.as_ref().unwrap())
    }

    pub(crate) fn db_path(&self) -> std::path::PathBuf {
        EnginePaths::under(self.dir.path().to_path_buf()).db
    }

    fn seed(&self) {
        let db = self.db.lock().unwrap();
        for (insz, name, role) in [
            (MANAGER, "Mia", "admin"),
            (CASHIER, "Carl", "cashier"),
            (APPRENTICE, "Ada", "waiter"),
            (NO_PIN, "Nora", "cashier"),
        ] {
            db.execute(
                "INSERT INTO users (insz, name, role, active) VALUES (?1, ?2, ?3, 1)
                 ON CONFLICT(insz) DO UPDATE SET name = excluded.name, role = excluded.role",
                [insz, name, role],
            )
            .unwrap();
            if insz != NO_PIN {
                let hash = bcrypt::hash(PIN, 4).unwrap();
                pos_db::queries::users::set_pin_hash(&db, insz, &hash).unwrap();
            }
        }
        db.execute_batch(
            "DELETE FROM translations; DELETE FROM modifiers; DELETE FROM modifier_groups;
             DELETE FROM menu_items; DELETE FROM categories;
             INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1), (2, 1, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, kitchen_printer, sort_order, active, sold_by_weight, open_price) VALUES
                (1, 1, 650, 'A', 1, 0, 1, 0, 0),
                (2, 2, 1202, 'B', 1, 1, 1, 0, 0),
                (3, 2, 900, 'B', 1, 2, 1, 0, 0),
                (4, 2, 1990, 'B', 1, 3, 1, 1, 0),
                (5, 2, 0, 'B', 1, 4, 1, 0, 1);
             INSERT INTO modifier_groups (id, menu_item_id, min_select, max_select, sort_order, active)
                VALUES (1, 3, 1, 2, 0, 1);
             INSERT INTO modifiers (id, group_id, price_cents, sort_order, active)
                VALUES (1, 1, 0, 0, 1), (2, 1, 150, 1, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value) VALUES
                ('category', 1, 'name', 'fr', 'Boissons'),
                ('category', 2, 'name', 'fr', 'Plats'),
                ('menu_item', 1, 'name', 'fr', 'Saké'),
                ('menu_item', 1, 'name', 'zh', '清酒'),
                ('menu_item', 2, 'name', 'fr', 'Maki saumon'),
                ('menu_item', 3, 'name', 'fr', 'Ramen'),
                ('menu_item', 4, 'name', 'fr', 'Bowl'),
                ('menu_item', 5, 'name', 'fr', 'Divers'),
                ('modifier_group', 1, 'name', 'fr', 'Garniture'),
                ('modifier', 1, 'name', 'fr', 'Doux'),
                ('modifier', 1, 'name', 'zh', '不辣'),
                ('modifier', 2, 'name', 'fr', 'Œuf');",
        )
        .unwrap();
    }

    // ── The till's screen ──────────────────────────────────────

    /// `insz` is logged in at the till.
    pub(crate) fn at_till(&self, insz: &str) {
        let user = {
            let db = self.db.lock().unwrap();
            pos_db::queries::users::get_user(&db, insz)
                .unwrap()
                .unwrap()
        };
        *self.session.lock().unwrap() = Some(user);
    }

    pub(crate) fn lock_till(&self) {
        *self.session.lock().unwrap() = None;
    }

    pub(crate) fn till_user(&self) -> Option<User> {
        self.session.lock().unwrap().clone()
    }

    /// Add a product at the till, whose operator is the manager.
    pub(crate) fn till_adds(&self, table: i32, product: i64, quantity: i32) -> i64 {
        self.at_till(MANAGER);
        let order = do_create_order(
            self,
            CreateOrderInput {
                order_type: pos_core::order::OrderType::DineIn,
                table_number: Some(table),
                user_insz: MANAGER.into(),
            },
        )
        .unwrap()
        .id;
        do_add_order_line(
            self,
            AddOrderLineInput {
                order_id: order,
                menu_item_id: product,
                quantity,
                modifiers_json: None,
                unit_price_cents: None,
            },
        )
        .unwrap();
        self.lock_till();
        order
    }

    // ── A handheld ─────────────────────────────────────────────

    pub(crate) fn try_pair(&self, secret: &str, hardware_id: &str) -> Result<Handheld, ErrorBody> {
        let reply = handheld::pair(
            self,
            &PairRequest {
                secret: secret.into(),
                hardware_id: hardware_id.into(),
                hardware_id_source: HardwareIdSource::Device,
                model: "V3H".into(),
                app_version: "1".into(),
            },
        )?;
        Ok(Handheld {
            id: reply.device_id,
            token: reply.device_token,
            session: None,
        })
    }

    pub(crate) fn paired(&self, hardware_id: &str) -> Handheld {
        let was = self.till_user();
        self.at_till(MANAGER);
        let started = handheld::begin_pairing(self, "Terrasse").unwrap();
        *self.session.lock().unwrap() = was;
        self.try_pair(&started.secret, hardware_id).unwrap()
    }

    /// Paired, with `insz` logged in.
    pub(crate) fn handheld(&self, hardware_id: &str, insz: &str) -> Handheld {
        let mut handheld = self.paired(hardware_id);
        self.log_in(&mut handheld, insz);
        handheld
    }

    pub(crate) fn log_in(&self, handheld: &mut Handheld, insz: &str) {
        handheld.session = Some(self.try_login(handheld, insz, PIN).unwrap());
    }

    pub(crate) fn try_login(
        &self,
        handheld: &Handheld,
        insz: &str,
        pin: &str,
    ) -> Result<String, ErrorBody> {
        let caller = self.caller(handheld);
        let name = {
            let db = self.db.lock().unwrap();
            pos_db::queries::users::get_user(&db, insz)
                .unwrap()
                .unwrap()
                .name
        };
        let staff = handheld::staff(self, &caller).unwrap().staff;
        let staff_id = staff.into_iter().find(|s| s.name == name).unwrap().staff_id;
        let pin = pin.to_string();
        handheld::login(self, &caller, &LoginRequest { staff_id, pin }).map(|r| r.session_token)
    }

    pub(crate) fn caller(&self, handheld: &Handheld) -> Caller {
        handheld::authenticate(self, &handheld.token, handheld.session.as_deref()).unwrap()
    }

    pub(crate) async fn send_as(
        &self,
        handheld: &Handheld,
        request_id: &str,
        table_number: i32,
        lines: &[NewLine],
    ) -> Result<SendReply, ErrorBody> {
        let request = SendRequest {
            request_id: request_id.into(),
            table_number,
            lines: lines.to_vec(),
        };
        handheld::send_order(self, &self.caller(handheld), &request).await
    }

    pub(crate) async fn send(
        &self,
        handheld: &Handheld,
        table: i32,
        lines: &[NewLine],
    ) -> SendReply {
        self.send_as(handheld, &uuid(), table, lines).await.unwrap()
    }

    pub(crate) async fn pre_bill(
        &self,
        handheld: &Handheld,
        request_id: &str,
        order_id: i64,
    ) -> Result<PreBillReply, ErrorBody> {
        let request_id = request_id.to_string();
        let request = PreBillRequest { request_id };
        handheld::pre_bill(self, &self.caller(handheld), order_id, &request).await
    }

    pub(crate) async fn intent(
        &self,
        handheld: &Handheld,
        reference: &str,
        order_id: i64,
        expected_cents: i64,
    ) -> Result<IntentReply, ErrorBody> {
        let request = IntentRequest {
            reference: reference.into(),
            order_id,
            expected_cents,
        };
        handheld::payment_intent(self, &self.caller(handheld), &request).await
    }

    pub(crate) async fn result(
        &self,
        handheld: &Handheld,
        reference: &str,
        result: CardResult,
    ) -> Result<PaymentReply, ErrorBody> {
        let request = ResultRequest { result };
        handheld::payment_result(self, &self.caller(handheld), reference, &request).await
    }

    // ── What is stored ─────────────────────────────────────────

    pub(crate) fn count(&self, sql: &str) -> i64 {
        let db = self.db.lock().unwrap();
        db.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    pub(crate) fn text(&self, sql: &str) -> Option<String> {
        let db = self.db.lock().unwrap();
        db.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    /// The status of the card payment `reference`.
    pub(crate) fn payment_status(&self, reference: &str) -> Option<String> {
        use rusqlite::OptionalExtension as _;
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT status FROM eft_payments WHERE reference = ?1",
            [reference],
            |r| r.get(0),
        )
        .optional()
        .unwrap()
    }

    pub(crate) fn sales(&self) -> i64 {
        self.count("SELECT COUNT(*) FROM fiscal_events WHERE event_type = 'N'")
    }

    /// The requests of `op` sent to the FDM.
    pub(crate) fn requests(&self, op: &str) -> Vec<Value> {
        self.fdm
            .sent_op(op)
            .iter()
            .map(|sent| sent.variables()["data"].clone())
            .collect()
    }

    pub(crate) fn set_role(&self, insz: &str, role: UserRole) {
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE users SET role = ?2 WHERE insz = ?1",
            [insz, role.as_str()],
        )
        .unwrap();
    }

    #[expect(clippy::fn_params_excessive_bools, reason = "a switch of the till")]
    pub(crate) fn set_training(&self, training_mode: bool) {
        self.config().training_mode = training_mode;
    }

    pub(crate) fn config(&self) -> std::sync::MutexGuard<'_, PosConfig> {
        self.engine.as_ref().unwrap().config.lock().unwrap()
    }

    /// The FDM is unreachable, or back.
    #[expect(clippy::fn_params_excessive_bools, reason = "a switch of the till")]
    pub(crate) fn fdm_up(&self, up: bool) {
        self.config().fdm_url = if up {
            self.fdm.url.clone()
        } else {
            "http://127.0.0.1:9/graphql".into()
        };
    }
}

impl std::ops::Deref for Till {
    type Target = pos_engine::state::AppState;

    fn deref(&self) -> &Self::Target {
        self.engine.as_ref().unwrap()
    }
}

/// The event and the ticket of a signed sale.
pub(crate) fn signed(reply: PaymentReply) -> (i64, Vec<u8>) {
    match reply.sale {
        SaleState::Signed {
            event_id, ticket, ..
        } => (event_id, ticket.escpos().unwrap()),
        other => panic!("not signed: {other:?}"),
    }
}
