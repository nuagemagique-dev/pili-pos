//! A till, the network and one handheld with its payment app.

use std::sync::Arc;
use std::time::Duration;

use pos_engine::commands::checkout::{PaymentPart, do_checkout_split};
use pos_engine::commands::eft::{ManualEftOutcome, do_eft_resolve_by_hand};
use pos_handheld::*;

use crate::device::{Extras, Keys, PaymentApp, Tap, eventually, timings};
use crate::proxy::Proxy;
use crate::till::{MANAGER, PIN, SAKE, TABLE, Till, port};

pub(crate) const HARDWARE: &str = "V3H-0001";
/// Two of [`SAKE`].
pub(crate) const TOTAL: i64 = 1300;

pub(crate) struct Rig {
    pub(crate) till: Till,
    pub(crate) proxy: Arc<Proxy>,
    pub(crate) app: PaymentApp,
    /// How long an unconfirmed draft is sent again by itself.
    pub(crate) resend_window: Duration,
    /// How long a yes of the till is not asked for again.
    pub(crate) ready_fresh: Duration,
    dir: tempfile::TempDir,
    client: Option<Arc<HandheldClient>>,
}

impl Rig {
    pub(crate) async fn unpaired(poll_hold: Duration) -> Self {
        let till = Till::start("simulator", poll_hold).await;
        let engine = till.engine();
        let status = till.lan.start_if_enabled(&engine).await.unwrap();
        let proxy = Proxy::start(&till, port(&status)).await;
        let mut rig = Self {
            till,
            proxy,
            app: PaymentApp::default(),
            resend_window: timings().resend_window,
            ready_fresh: timings().ready_fresh,
            dir: tempfile::tempdir().unwrap(),
            client: None,
        };
        rig.open();
        rig
    }

    /// Paired, and the cashier logged in.
    pub(crate) async fn ready() -> Self {
        let rig = Self::unpaired(Duration::from_secs(2)).await;
        rig.pair().await;
        rig.log_in().await;
        rig
    }

    /// With [`TOTAL`] on the table, signed.
    pub(crate) async fn served() -> (Self, i64) {
        let rig = Self::ready().await;
        rig.draft(2);
        let sent = rig.client().draft_send(TABLE).await.unwrap();
        assert!(sent.registered, "{:?}", sent.pending);
        assert_eq!(sent.order.due_cents, TOTAL);
        (rig, sent.order.order_id)
    }

    fn open(&mut self) {
        let mut timings = timings();
        timings.resend_window = self.resend_window;
        timings.ready_fresh = self.ready_fresh;
        let client = HandheldClient::open_with(
            self.dir.path().to_str().unwrap(),
            Arc::<Keys>::default(),
            DeviceInfo {
                hardware_id: Some(HARDWARE.to_owned()),
                model: "V3H".to_owned(),
                app_version: "1.0.0".to_owned(),
            },
            timings,
        );
        self.client = Some(client.unwrap());
    }

    /// The app dies and is started again; nobody is logged in.
    pub(crate) fn restart_app(&mut self) {
        let client = self.client.take().unwrap();
        assert_eq!(Arc::strong_count(&client), 1, "somebody still uses it");
        drop(client);
        self.open();
    }

    /// The till stops and starts, which ends the session.
    pub(crate) async fn restart_till(&mut self) {
        self.till.restart().await;
        self.log_in().await;
    }

    pub(crate) fn client(&self) -> &Arc<HandheldClient> {
        self.client.as_ref().unwrap()
    }

    pub(crate) async fn pair(&self) {
        let code = self.till.pairing_code().await;
        self.client()
            .pair(self.proxy.qr(&code), None)
            .await
            .unwrap();
    }

    /// The device this handheld is at the till, the last one paired.
    pub(crate) fn device_id(&self) -> i64 {
        self.till.count("SELECT MAX(id) FROM handheld_devices")
    }

    /// Revoked, seen by the client, and paired again.
    pub(crate) async fn pair_again(&self) {
        self.till.revoke(self.device_id()).await;
        eventually("unpaired", || self.client().phase() == Phase::Unpaired).await;
        self.pair().await;
        self.log_in().await;
    }

    pub(crate) async fn log_in(&self) {
        let staff = self.client().staff().await.unwrap();
        let carl = staff.iter().find(|s| s.name == "Carl").unwrap();
        let login = self
            .client()
            .login(carl.staff_id.clone(), PIN.to_owned())
            .await;
        assert!(login.unwrap().can_charge);
        self.client().menu().await.unwrap();
    }

    pub(crate) fn draft(&self, quantity: i32) {
        let line = NewLine {
            product_id: SAKE,
            quantity,
            option_ids: Vec::new(),
            note: None,
        };
        self.client().draft_add(TABLE, line).unwrap();
    }

    // ── Payment ──

    pub(crate) async fn start(&self, order: i64, cents: i64) -> String {
        let payment = self.client().payment_start(order, cents).await.unwrap();
        assert_eq!(payment.step, PaymentStep::ReadyToLaunch);
        payment.reference
    }

    /// Open the payment app, tap, and hand its answer over.
    pub(crate) async fn tap(&mut self, reference: &str, tap: Tap) {
        let launch = self
            .client()
            .payment_launch(reference.into())
            .await
            .unwrap();
        let extras = self.app.charge(&launch, tap);
        self.answer(reference, extras).await;
    }

    pub(crate) async fn answer(&self, reference: &str, extras: Extras) {
        self.client()
            .payment_answer(reference.into(), extras)
            .await
            .unwrap();
    }

    /// The payment app was opened and nobody can tell what became of it.
    pub(crate) async fn lose_sight(&mut self, reference: &str) {
        let launch = self
            .client()
            .payment_launch(reference.into())
            .await
            .unwrap();
        self.app.charge(&launch, Tap::Approve);
        self.answer(reference, None).await;
        for _ in 0..3 {
            self.client().payment_recover(reference.into()).unwrap();
            self.answer(reference, None).await;
        }
        self.reaches(reference, &PaymentStep::Unknown).await;
        eventually("the till knows", || self.status(reference) == "unknown").await;
    }

    pub(crate) fn step(&self, reference: &str) -> PaymentStep {
        self.client().payment(reference.into()).unwrap().step
    }

    pub(crate) async fn reaches(&self, reference: &str, wanted: &PaymentStep) {
        for _ in 0..1000 {
            if self.step(reference) == *wanted {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let payment = self.client().payment(reference.into());
        panic!("never {wanted:?}: {payment:?}");
    }

    /// What the till has of a payment, "none" without a row.
    pub(crate) fn status(&self, reference: &str) -> String {
        let db = self.till.db.lock().unwrap();
        let sql = "SELECT COALESCE(MAX(status), 'none') FROM eft_payments WHERE reference = ?1";
        db.query_row(sql, [reference], |r| r.get(0)).unwrap()
    }

    /// A manager decides at the till.
    pub(crate) fn resolve_by_hand(&self, reference: &str, outcome: ManualEftOutcome) {
        self.till.at_till(MANAGER);
        let id = self.till.count(&format!(
            "SELECT id FROM eft_payments WHERE reference = '{reference}'"
        ));
        let why = "journal".to_owned();
        do_eft_resolve_by_hand(&self.till, id, outcome, why, MANAGER.into(), PIN.into()).unwrap();
        self.till.lock_till();
    }

    /// The FDM is unreachable, or back.
    #[expect(clippy::fn_params_excessive_bools, reason = "a switch of the FDM")]
    pub(crate) fn fdm_up(&self, up: bool) {
        self.till.config.lock().unwrap().fdm_url = if up {
            self.till.fdm.url.clone()
        } else {
            "http://127.0.0.1:9/graphql".to_owned()
        };
    }

    /// The manager cashes the order at the till with its approved card.
    pub(crate) async fn cash_at_till(&self, order: i64) {
        self.till.at_till(MANAGER);
        let card = self.till.count("SELECT id FROM eft_payments");
        let part = PaymentPart::terminal(TOTAL, card);
        let sold = do_checkout_split(&self.till, order, &[part], None).await;
        assert!(sold.unwrap().success);
        self.till.lock_till();
    }

    // ── What must hold at the end ──

    pub(crate) fn sales(&self) -> i64 {
        self.till
            .count("SELECT COUNT(*) FROM fiscal_events WHERE event_type = 'N'")
    }

    /// The VAT tickets waiting for this device's printer.
    pub(crate) fn tickets(&self) -> Vec<PrintJob> {
        let jobs = self.client().print_jobs().unwrap();
        let is_ticket = |job: &PrintJob| job.kind == PrintKind::VatTicket;
        jobs.into_iter().filter(is_ticket).collect()
    }

    /// `charges` launches of the payment app (a second one of the same
    /// payment panics by itself) and `sales` sales, each with one ticket on
    /// this device: also after everything had the time to happen again.
    pub(crate) async fn check(&self, charges: usize, sales: usize) {
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(self.app.charges(), charges, "launches");
        assert_eq!(usize::try_from(self.sales()), Ok(sales), "sales");
        assert_eq!(self.tickets().len(), sales, "tickets");
        let twice = "SELECT COUNT(*) FROM (SELECT 1 FROM eft_payments
                     WHERE used_event_id IS NOT NULL GROUP BY order_id
                     HAVING COUNT(DISTINCT used_event_id) > 1)";
        assert_eq!(self.till.count(twice), 0, "one order in two sales");
    }
}
