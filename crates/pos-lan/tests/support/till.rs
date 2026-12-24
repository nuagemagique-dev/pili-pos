//! A till with its handheld server, on disk, over the mock FDM: it can be
//! stopped and started again. Shared with the end-to-end tests of
//! `pos-handheld`.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;

use pos_core::config::PosConfig;
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};
use pos_engine::engine::{ConfigSource, Engine, EngineConfig, EnginePaths, EngineTimers};
use pos_engine_testkit::{LossyFdm, TestApp};
use pos_lan::types::PairingCode;
use pos_lan::{Handhelds, Options, Status};

pub(crate) const MANAGER: &str = "12345678958";
pub(crate) const CASHIER: &str = "85010100115";
pub(crate) const PIN: &str = "4711";
/// bcrypt of [`PIN`], at the lowest cost.
const PIN_HASH: &str = "$2b$04$abcdefghijklmnopqrstuuT57TjTndrTHcYzjV4dkjroNKHaFmIUq";
pub(crate) const TABLE: i32 = 5;
pub(crate) const SAKE: i64 = 1; // 6,50

pub(crate) struct Till {
    dir: tempfile::TempDir,
    engine: Option<Arc<Engine>>,
    config: PosConfig,
    pub(crate) options: Options,
    pub(crate) lan: Handhelds,
    pub(crate) fdm: LossyFdm,
}

impl Till {
    /// Switched on and listening, with a manager and a cashier.
    pub(crate) async fn start(provider: &str, poll_hold: Duration) -> Self {
        let fdm = LossyFdm::start().await;
        let mut config = TestApp::new().await.state.config.lock().unwrap().clone();
        config.fdm_url.clone_from(&fdm.url);
        config.restaurant_name = "Tokyo Test".into();
        let options = Options {
            address: IpAddr::V4(Ipv4Addr::LOCALHOST),
            port: Some(0),
            poll_hold,
        };
        let mut till = Self {
            dir: tempfile::tempdir().unwrap(),
            engine: None,
            config,
            options,
            lan: Handhelds::new(options),
            fdm,
        };
        till.open();
        till.seed();
        till.at_till(MANAGER);
        let engine = till.engine();
        till.lan
            .set_provider(&engine, provider.into(), true)
            .await
            .unwrap();
        till.lan.set_enabled(&engine, true).await.unwrap();
        till.lock_till();
        till
    }

    fn open(&mut self) {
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

    /// The till closes: every reference to the engine must go by itself.
    pub(crate) async fn close(&mut self) {
        let engine = self.engine.take().unwrap();
        self.config = engine.config.lock().unwrap().clone();
        engine.shutdown();
        for _ in 0..1000 {
            if Arc::strong_count(&engine) == 1 {
                self.lan.stop().await;
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the server still holds the engine");
    }

    /// Closed, then started again on the same files and the same port.
    pub(crate) async fn restart(&mut self) {
        let status = self.lan.start_if_enabled(&self.engine()).await.unwrap();
        let port = port(&status);
        self.close().await;
        self.options.port = Some(port);
        self.lan = Handhelds::new(self.options);
        self.open();
        let again = self.lan.start_if_enabled(&self.engine()).await.unwrap();
        assert_eq!(again.listening, status.listening);
    }

    pub(crate) fn engine(&self) -> Arc<Engine> {
        Arc::clone(self.engine.as_ref().unwrap())
    }

    pub(crate) fn data_dir(&self) -> &std::path::Path {
        self.dir.path()
    }

    /// One category; Saké, and Maki saumon at 12,02.
    fn seed(&self) {
        let db = self.db.lock().unwrap();
        for (insz, name, role) in [(MANAGER, "Mia", "admin"), (CASHIER, "Carl", "cashier")] {
            db.execute(
                "INSERT INTO users (insz, name, role, active) VALUES (?1, ?2, ?3, 1)
                 ON CONFLICT(insz) DO UPDATE SET name = excluded.name, role = excluded.role",
                [insz, name, role],
            )
            .unwrap();
            pos_db::queries::users::set_pin_hash(&db, insz, PIN_HASH).unwrap();
        }
        db.execute_batch(
            "DELETE FROM translations; DELETE FROM modifiers; DELETE FROM modifier_groups;
             DELETE FROM menu_items; DELETE FROM categories;
             INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, kitchen_printer, sort_order, active) VALUES
                (1, 1, 650, 'A', 1, 0, 1), (2, 1, 1202, 'B', 1, 1, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value) VALUES
                ('category', 1, 'name', 'fr', 'Carte'),
                ('menu_item', 1, 'name', 'fr', 'Saké'),
                ('menu_item', 2, 'name', 'fr', 'Maki saumon');",
        )
        .unwrap();
    }

    // ── The till's screen ──

    pub(crate) fn at_till(&self, insz: &str) {
        let user = {
            let db = self.db.lock().unwrap();
            pos_db::queries::users::get_user(&db, insz).unwrap()
        };
        *self.session.lock().unwrap() = Some(user.unwrap());
    }

    pub(crate) fn lock_till(&self) {
        *self.session.lock().unwrap() = None;
    }

    /// The code on the till's screen.
    pub(crate) async fn pairing_code(&self) -> PairingCode {
        self.at_till(MANAGER);
        let engine = self.engine();
        let view = self.lan.begin_pairing(&engine, "Terrasse".into()).await;
        self.lock_till();
        PairingCode::decode(&view.unwrap().qr_text).unwrap()
    }

    pub(crate) async fn revoke(&self, device_id: i64) {
        self.at_till(MANAGER);
        self.lan.revoke(&self.engine(), device_id).await.unwrap();
        self.lock_till();
    }

    /// Add a product on the table at the till, then leave its screen.
    pub(crate) fn till_adds(&self, product: i64) -> i64 {
        self.at_till(MANAGER);
        let order = do_create_order(
            self,
            CreateOrderInput {
                order_type: pos_core::order::OrderType::DineIn,
                table_number: Some(TABLE),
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
                quantity: 1,
                modifiers_json: None,
                unit_price_cents: None,
            },
        )
        .unwrap();
        self.lock_till();
        order
    }

    // ── What is stored ──

    pub(crate) fn count(&self, sql: &str) -> i64 {
        let db = self.db.lock().unwrap();
        db.query_row(sql, [], |r| r.get(0)).unwrap()
    }
}

impl std::ops::Deref for Till {
    type Target = pos_engine::state::AppState;

    fn deref(&self) -> &Self::Target {
        self.engine.as_ref().unwrap()
    }
}

/// The port the server listens on.
pub(crate) fn port(status: &Status) -> u16 {
    let address = status.listening.as_deref().expect("listening");
    address.rsplit(':').next().unwrap().parse().unwrap()
}
