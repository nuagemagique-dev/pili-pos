//! A "Fin de service" forgotten on an earlier day:
//!
//! - the person of the open session is told, gives the hour they left at,
//!   and their departure then their arrival are signed, dated of now;
//! - the hour is local data: no request and no archived event carries it;
//! - an hour that is not one of that day stores and signs nothing;
//! - a departure the FDM refuses leaves the shift open, to be tried again,
//!   and a repeated call never ends the shift that follows;
//! - a manager sees the shifts that ran over their day and corrects the hour;
//! - a badge scan ends the forgotten shift and starts the one of today;
//! - "one tap" (staff switch) still knows who identified themself.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use chrono_tz::Europe::Brussels;
use pos_engine::commands::access::{ERR_FORBIDDEN, ERR_NOT_LOGGED_IN};
use pos_engine::commands::auth::{do_login, do_logout};
use pos_engine::commands::badges::{
    BadgeOutcomeKind, BadgeSettingsInput, do_badge_tap, do_link_badge, do_set_badge_settings,
};
use pos_engine::commands::errors;
use pos_engine::commands::forgotten_shifts::{
    do_close_forgotten_shift, do_get_forgotten_shift, do_list_forgotten_shifts,
    do_set_shift_left_at,
};
use pos_engine::commands::staff_switch::{do_get_staff_switch, do_set_staff_switch};
use pos_engine::{
    ConfigSource, Engine, EngineConfig, EnginePaths, EngineTimers, EventSink, HttpTls,
    SoftwareIdentity,
};
use pos_engine_testkit::*;
use serde_json::json;
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const MANAGER: &str = "85073003328";
const WAITER: &str = "84022899837";
const PIN: &str = "4321";

struct Quiet;

impl EventSink for Quiet {
    fn emit(&self, _: pos_engine::EngineEvent) {}
}

/// An engine with its presence worker, a manager and a waiter.
struct Rig {
    engine: Engine,
    fdm: MockServer,
    _dir: tempfile::TempDir,
}

impl Rig {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let hour = Duration::from_secs(3600);
        let engine = Engine::open(EngineConfig {
            paths: EnginePaths::under(dir.path().to_path_buf()),
            config: ConfigSource::DevelopmentDefaults,
            events: Arc::new(Quiet),
            timers: EngineTimers {
                auto_z: hour,
                mail_outbox: hour,
                presence_retry: Duration::from_millis(100),
                badge_repeat: Duration::ZERO,
                ..EngineTimers::default()
            },
            identity: SoftwareIdentity::new("pili-pos/1.0.0").unwrap(),
            http_tls: HttpTls::Platform,
            device_id_override: None,
            support_program: None,
            allow_newer_db: false,
        })
        .expect("open the engine");
        let fdm = MockServer::start().await;
        engine.config.lock().unwrap().fdm_url = format!("{}/graphql", fdm.uri());
        {
            let db = engine.db.lock().unwrap();
            let hash = bcrypt::hash(PIN, 4).unwrap();
            for (insz, name, role) in [(MANAGER, "Li", "admin"), (WAITER, "Anna", "waiter")] {
                db.execute(
                    "INSERT INTO users (insz, name, role, active) VALUES (?1, ?2, ?3, 1)",
                    [insz, name, role],
                )
                .unwrap();
                pos_db::queries::users::set_pin_hash(&db, insz, &hash).unwrap();
            }
        }
        let rig = Self {
            engine,
            fdm,
            _dir: dir,
        };
        rig.fdm_signs().await;
        rig.engine
            .start_background(&tokio::runtime::Handle::current());
        rig
    }

    async fn fdm_signs(&self) {
        self.fdm.reset().await;
        for (uc, mutation) in [("M140", "signWorkIn"), ("M141", "signWorkOut")] {
            let envelope = read_response_envelope(&load_uc(&basic_set_root(), uc));
            Mock::given(method("POST"))
                .and(path("/graphql"))
                .and(body_string_contains(mutation))
                .respond_with(EchoRequest(envelope))
                .mount(&self.fdm)
                .await;
        }
    }

    async fn fdm_refuses(&self) {
        self.fdm.reset().await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "errors": [{ "message": "internal FDM error (synthetic, from the test suite)" }]
            })))
            .mount(&self.fdm)
            .await;
    }

    /// `insz` clocked in at 18:00 (Belgium) `days` days ago and is still on
    /// shift. Returns the shift and its start.
    fn on_shift_since(&self, insz: &str, days: i64) -> (i64, DateTime<Utc>) {
        let start = six_pm(days);
        let db = self.engine.db.lock().unwrap();
        db.execute(
            "INSERT INTO staff_shifts (user_insz, started_at) VALUES (?1, ?2)",
            [insz, &text(start)],
        )
        .unwrap();
        (db.last_insert_rowid(), start)
    }

    fn login(&self, insz: &str) {
        do_login(&self.engine, insz.into(), Some(PIN.into())).expect("login");
    }

    /// What was archived for `insz`: the operations, in order.
    fn work_events(&self, insz: &str) -> Vec<String> {
        let db = self.engine.db.lock().unwrap();
        let mut stmt = db
            .prepare(
                "SELECT fdm_response_json FROM fiscal_events
                 WHERE event_type = 'S' AND user_insz = ?1 ORDER BY id",
            )
            .unwrap();
        stmt.query_map([insz], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|answer| {
                let answer: serde_json::Value = serde_json::from_str(&answer.unwrap()).unwrap();
                answer["eventOperation"].as_str().unwrap().to_string()
            })
            .collect()
    }

    /// Wait for `n` archived presence events, then give a stray one the
    /// time to show.
    async fn wait_events(&self, insz: &str, n: usize) -> Vec<String> {
        for _ in 0..500 {
            if self.work_events(insz).len() >= n {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        self.work_events(insz)
    }

    fn open_shifts(&self, insz: &str) -> i64 {
        let db = self.engine.db.lock().unwrap();
        db.query_row(
            "SELECT COUNT(*) FROM staff_shifts WHERE user_insz = ?1 AND ended_at IS NULL",
            [insz],
            |r| r.get(0),
        )
        .unwrap()
    }

    fn departures(&self) -> i64 {
        let db = self.engine.db.lock().unwrap();
        db.query_row("SELECT COUNT(*) FROM shift_departures", [], |r| r.get(0))
            .unwrap()
    }

    async fn stop(self) {
        self.engine.shutdown();
        for task in self.engine.take_background_tasks() {
            task.await.expect("a loop panicked");
        }
    }
}

/// 18:00 in Belgium, `days` days ago. 18:00 exists once every day.
fn six_pm(days: i64) -> DateTime<Utc> {
    (Utc::now().with_timezone(&Brussels).date_naive() - chrono::Duration::days(days))
        .and_hms_opt(18, 0, 0)
        .unwrap()
        .and_local_timezone(Brussels)
        .unwrap()
        .with_timezone(&Utc)
}

fn text(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_person_gives_the_hour_then_leaves_and_arrives() {
    let rig = Rig::start().await;
    // Two days, so the test also holds between midnight and 05:00.
    let (shift, start) = rig.on_shift_since(WAITER, 2);
    assert_eq!(
        do_get_forgotten_shift(&rig.engine).unwrap_err(),
        ERR_NOT_LOGGED_IN
    );

    rig.login(WAITER);
    let told = do_get_forgotten_shift(&rig.engine).unwrap().unwrap();
    assert_eq!((told.shift_id, told.name.as_str()), (shift, "Anna"));
    assert_eq!(told.started_at, text(start));
    assert_eq!((told.ended_at, told.left_at), (None, None));
    // The login alone registers nothing: they are still on shift.
    assert_eq!(rig.wait_events(WAITER, 0).await.len(), 0);

    for refused in ["17:30", "05:00", "25:00", "tard"] {
        assert_eq!(
            do_close_forgotten_shift(&rig.engine, refused.into())
                .await
                .unwrap_err(),
            errors::SHIFT_LEFT_AT_INVALID,
            "{refused}"
        );
    }
    assert_eq!(rig.departures(), 0);

    let closed = do_close_forgotten_shift(&rig.engine, "22:47".into())
        .await
        .unwrap();
    assert!(closed.success, "{:?}", closed.error);
    assert_eq!(rig.wait_events(WAITER, 2).await, ["WORK_OUT", "WORK_IN"]);
    assert_eq!(rig.open_shifts(WAITER), 1);
    assert_eq!(do_get_forgotten_shift(&rig.engine).unwrap(), None);

    // A second tap changes nothing.
    let again = do_close_forgotten_shift(&rig.engine, "22:47".into())
        .await
        .unwrap();
    assert!(again.success);
    assert_eq!(rig.wait_events(WAITER, 3).await.len(), 2);
    assert_eq!(rig.departures(), 1);

    // The hour is in no request and no archived event.
    let left = start + chrono::Duration::minutes(4 * 60 + 47);
    for hour in ["22:47", &text(left)[..16]] {
        for request in rig.fdm.received_requests().await.unwrap() {
            assert!(!String::from_utf8_lossy(&request.body).contains(hour));
        }
        let archived: i64 = rig
            .engine
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM fiscal_events
                 WHERE instr(event_data_json || fdm_response_json, ?1) > 0",
                [hour],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(archived, 0, "{hour}");
    }

    // The manager finds it, and corrects it.
    assert_eq!(
        do_list_forgotten_shifts(&rig.engine).unwrap_err(),
        ERR_FORBIDDEN
    );
    assert_eq!(
        do_set_shift_left_at(&rig.engine, shift, "23:00").unwrap_err(),
        ERR_FORBIDDEN
    );
    do_logout(&rig.engine).unwrap();
    rig.login(MANAGER);
    let list = do_list_forgotten_shifts(&rig.engine).unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0].ended_at.is_some());
    assert_eq!(list[0].left_at, Some(text(left)));
    let list = do_set_shift_left_at(&rig.engine, shift, "23:00").unwrap();
    assert_eq!(
        list[0].left_at,
        Some(text(start + chrono::Duration::hours(5)))
    );
    assert_eq!(rig.departures(), 2, "the first hour is kept");
    rig.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_shift_of_today_is_not_forgotten() {
    let rig = Rig::start().await;
    rig.login(MANAGER);
    assert_eq!(rig.wait_events(MANAGER, 1).await, ["WORK_IN"]);
    assert_eq!(do_get_forgotten_shift(&rig.engine).unwrap(), None);
    assert_eq!(do_list_forgotten_shifts(&rig.engine).unwrap(), []);
    let shift: i64 = rig
        .engine
        .db
        .lock()
        .unwrap()
        .query_row("SELECT id FROM staff_shifts", [], |r| r.get(0))
        .unwrap();
    for id in [shift, 999] {
        assert_eq!(
            do_set_shift_left_at(&rig.engine, id, "23:00").unwrap_err(),
            errors::PRESENCE_NOT_IN
        );
    }
    rig.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_departure_the_fdm_refuses_is_tried_again() {
    let rig = Rig::start().await;
    rig.on_shift_since(WAITER, 2);
    rig.login(WAITER);
    rig.fdm_refuses().await;
    let refused = do_close_forgotten_shift(&rig.engine, "23:00".into())
        .await
        .unwrap();
    assert!(!refused.success);
    assert_eq!(rig.wait_events(WAITER, 0).await.len(), 0);
    assert!(do_get_forgotten_shift(&rig.engine).unwrap().is_some());

    rig.fdm_signs().await;
    let closed = do_close_forgotten_shift(&rig.engine, "23:00".into())
        .await
        .unwrap();
    assert!(closed.success, "{:?}", closed.error);
    assert_eq!(rig.wait_events(WAITER, 2).await, ["WORK_OUT", "WORK_IN"]);
    rig.stop().await;
}

/// The departure was archived behind the person's back (a lost answer that
/// came back): the next tap registers the arrival, and no second departure.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_shift_ended_meanwhile_still_gets_its_arrival() {
    let rig = Rig::start().await;
    rig.on_shift_since(WAITER, 2);
    rig.login(WAITER);
    rig.wait_events(WAITER, 0).await;
    pos_db::queries::shifts::close_shift(&rig.engine.db.lock().unwrap(), WAITER, None).unwrap();
    let closed = do_close_forgotten_shift(&rig.engine, "23:00".into())
        .await
        .unwrap();
    assert!(closed.success);
    assert_eq!(rig.wait_events(WAITER, 1).await, ["WORK_IN"]);
    assert_eq!(rig.open_shifts(WAITER), 1);
    rig.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn training_neither_tells_nor_closes_it() {
    let rig = Rig::start().await;
    rig.on_shift_since(WAITER, 2);
    rig.login(WAITER);
    rig.wait_events(WAITER, 0).await;
    rig.engine.config.lock().unwrap().training_mode = true;
    assert_eq!(do_get_forgotten_shift(&rig.engine).unwrap(), None);
    assert_eq!(
        do_close_forgotten_shift(&rig.engine, "23:00".into())
            .await
            .unwrap_err(),
        errors::PRESENCE_TRAINING
    );
    assert_eq!(rig.departures(), 0);
    rig.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_badge_ends_the_forgotten_shift_and_starts_the_one_of_today() {
    let rig = Rig::start().await;
    let (shift, _) = rig.on_shift_since(WAITER, 2);
    rig.login(MANAGER);
    do_set_badge_settings(
        &rig.engine,
        BadgeSettingsInput {
            reader: "usb".into(),
            login_enabled: false,
            wedge_max_gap_ms: 50,
            wedge_min_len: 6,
            wedge_max_len: 32,
        },
    )
    .unwrap();
    let token = "04A1B2C3D4";
    do_link_badge(&rig.engine, WAITER.into(), token.into(), Some(PIN.into())).unwrap();

    let scan = || do_badge_tap(&rig.engine, token.into(), false);
    assert_eq!(scan().await.unwrap().kind, BadgeOutcomeKind::ClockIn);
    assert_eq!(rig.wait_events(WAITER, 2).await, ["WORK_OUT", "WORK_IN"]);
    // The hour is for the manager to give.
    let list = do_list_forgotten_shifts(&rig.engine).unwrap();
    assert_eq!((list[0].shift_id, &list[0].left_at), (shift, &None));
    // The next scan is an ordinary departure.
    assert_eq!(scan().await.unwrap().kind, BadgeOutcomeKind::ClockOut);
    assert_eq!(rig.open_shifts(WAITER), 0);
    rig.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_tap_still_works_after_it() {
    let rig = Rig::start().await;
    rig.on_shift_since(MANAGER, 2);
    rig.login(MANAGER);
    do_set_staff_switch(&rig.engine, true).unwrap();
    do_close_forgotten_shift(&rig.engine, "23:00".into())
        .await
        .unwrap();
    assert_eq!(rig.wait_events(MANAGER, 2).await, ["WORK_OUT", "WORK_IN"]);
    assert_eq!(do_get_staff_switch(&rig.engine).unwrap().ready, [MANAGER]);
    rig.stop().await;
}
