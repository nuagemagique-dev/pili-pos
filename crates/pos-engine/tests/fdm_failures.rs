//! What a restaurant does to the link between the till and the FDM: answers
//! lost, cut or late, a cable pulled, a power cut, a till killed while it
//! prints. Whatever happens and whatever the operator does next, each
//! operation is signed once.
//!
//! Every test ends with the comparison of the archive and what the FDM
//! signed (`TestApp::reconcile`), and runs against the mock or against the
//! program of the Pili FDM (`scripts/pili_fdm_tests.sh`).

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::future::Future;
use std::pin::pin;
use std::task::Poll;
use std::time::Duration;

use pos_engine_testkit as common;

use common::acts::{ACTS, Act, OPERATOR, act, money, prepare};
use common::*;

use pos_core::user::UserRole;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::errors;
use pos_engine::commands::financial::{DrawerAfter, do_open_drawer_fiscal};
use pos_engine::commands::report::{close_overdue_day, do_generate_x_report, do_generate_z_report};

const COLLEAGUE: &str = "85073003328";

async fn setup() -> (TestApp, LossyFdm) {
    let fdm = LossyFdm::start().await;
    let app = TestApp::new().await;
    app.use_lossy_fdm(&fdm);
    app.login_as(OPERATOR, UserRole::Admin);
    (app, fdm)
}

fn restart(app: &mut TestApp) {
    app.restart();
    app.login_as(OPERATOR, UserRole::Admin);
}

/// The minute tick, when the FDM answers again.
async fn tick(app: &TestApp) {
    assert_eq!(close_overdue_day(&app.state).await, Ok(false));
    assert!(app.open_pending().is_none());
}

/// How many events the FDM signed for the requests `op` sent after `before`.
fn signed_since(fdm: &LossyFdm, op: &str, before: usize) -> usize {
    let mut bodies: Vec<String> = fdm.sent_op(op)[before..]
        .iter()
        .filter(|s| s.answer.is_some())
        .map(|s| s.body.clone())
        .collect();
    bodies.sort();
    bodies.dedup();
    bodies.len()
}

fn is_report(op: &str) -> bool {
    op.starts_with("signReport")
}

/// The comparison is only worth something against the FDM asked for.
#[tokio::test]
async fn the_expected_fdm_answers() {
    let (app, fdm) = setup().await;
    app.sell_cash(1_200).await;
    let id = app.fiscal_events()[0].fdm_id.clone().unwrap();
    let expected = if fdm.is_pili() { "SIM" } else { "MCK" };
    assert!(id.starts_with(expected), "{id}");
}

// ── A broken answer, every operation ───────────────────────────────

/// Break the first answer with `fate`, then try again, after the tick or
/// before it.
async fn broken_then_retried(fate: Fate) {
    for ticked in [true, false] {
        for (name, op) in ACTS {
            let (app, fdm) = setup().await;
            let what = prepare(&app, name).await;
            let before = fdm.sent_op(op).len();
            fdm.first(op, fate);
            let error = act(&app, &what).await.unwrap_err();
            assert!(
                error.contains(errors::FDM_ANSWER_PENDING),
                "{name}: {error}"
            );
            if ticked {
                tick(&app).await;
            }
            assert_eq!(act(&app, &what).await, Ok(()), "{name}, {fate:?}");
            assert_eq!(signed_since(&fdm, op, before), 1, "{name}, {fate:?}");
        }
    }
}

#[tokio::test]
async fn an_answer_cut_in_the_middle_signs_nothing_twice() {
    Box::pin(broken_then_retried(Fate::CutAnswer)).await;
}

#[tokio::test]
async fn an_empty_502_signs_nothing_twice() {
    Box::pin(broken_then_retried(Fate::BadGateway)).await;
}

/// The FDM signs and answers after the till stopped waiting (10 s).
#[tokio::test]
async fn an_answer_later_than_the_till_waits_signs_nothing_twice() {
    let (app, fdm) = setup().await;
    let what = prepare(&app, "sale").await;
    fdm.first("signSale", Fate::Delay(Duration::from_secs(12)));
    let error = act(&app, &what).await.unwrap_err();
    assert!(error.contains(errors::FDM_ANSWER_PENDING), "{error}");
    assert_eq!(act(&app, &what).await, Ok(()));
    assert_eq!(signed_since(&fdm, "signSale", 0), 1);
}

// ── The FDM leaves the network ─────────────────────────────────────

/// Unreachable, the FDM was never asked: nothing is signed or kept, and
/// the operation goes through once it is back.
#[tokio::test]
async fn with_the_cable_pulled_nothing_is_signed_and_then_it_is_once() {
    for (name, op) in ACTS {
        let (app, fdm) = setup().await;
        let what = prepare(&app, name).await;
        let (events, before) = (app.fiscal_events().len(), fdm.sent_op(op).len());
        fdm.unplug().await;
        act(&app, &what).await.unwrap_err();
        assert_eq!(app.fiscal_events().len(), events, "{name}");
        assert!(app.open_pending().is_none(), "{name}: never sent");
        fdm.plug().await;
        assert_eq!(act(&app, &what).await, Ok(()), "{name}");
        assert_eq!(signed_since(&fdm, op, before), 1, "{name}");
    }
}

/// The FDM signs, loses its power before it answers, and comes back.
#[tokio::test]
async fn a_power_cut_of_the_fdm_signs_nothing_twice() {
    for (name, op) in ACTS {
        let (app, fdm) = setup().await;
        let what = prepare(&app, name).await;
        let before = fdm.sent_op(op).len();
        fdm.lose_first(op);
        act(&app, &what).await.unwrap_err();
        fdm.unplug().await;
        act(&app, &what).await.unwrap_err();
        assert!(app.open_pending().is_some(), "{name}: still awaited");
        fdm.power_cut().await;
        assert_eq!(act(&app, &what).await, Ok(()), "{name}");
        assert_eq!(signed_since(&fdm, op, before), 1, "{name}");
    }
}

// ── Something else is done before the retry ────────────────────────

/// What happens between the lost answer and the retry.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Between {
    /// The same person sells something else.
    Sale,
    /// A colleague logs in, sells, and gives the till back.
    Colleague,
    /// The day is closed.
    Z,
}

async fn retried_after(between: Between) {
    for (name, op) in ACTS {
        // A report after another event has other figures: a new one, see
        // `a_report_asked_after_another_sale_is_a_new_one`.
        if is_report(op) {
            continue;
        }
        let (app, fdm) = setup().await;
        let what = prepare(&app, name).await;
        let before = fdm.sent_op(op).len();
        fdm.lose_first(op);
        act(&app, &what).await.unwrap_err();
        let mut others = 0;
        match between {
            Between::Sale => {
                app.sell_cash(700).await;
                others = usize::from(op == "signSale");
            }
            Between::Colleague => {
                app.login_as(COLLEAGUE, UserRole::Cashier);
                app.sell_cash(700).await;
                others = usize::from(op == "signSale");
                app.login_as(OPERATOR, UserRole::Admin);
            }
            Between::Z => {
                let z = do_generate_z_report(&app.state, OPERATOR.into())
                    .await
                    .unwrap();
                assert!(z.success, "{name}: {:?}", z.error);
            }
        }
        assert_eq!(act(&app, &what).await, Ok(()), "{name}, {between:?}");
        assert_eq!(
            signed_since(&fdm, op, before),
            1 + others,
            "{name}, {between:?}"
        );
    }
}

#[tokio::test]
async fn another_sale_before_the_retry_signs_nothing_twice() {
    Box::pin(retried_after(Between::Sale)).await;
}

#[tokio::test]
async fn a_colleague_before_the_retry_signs_nothing_twice() {
    Box::pin(retried_after(Between::Colleague)).await;
}

#[tokio::test]
async fn a_z_before_the_retry_signs_nothing_twice() {
    Box::pin(retried_after(Between::Z)).await;
}

// ── The till dies between the archive and the screen ───────────────

/// Run `operation` until its event is archived and it waits for something
/// else (the printer), then drop it there, as the end of the process does.
/// `false` when it ended without such a moment.
async fn killed_once_archived(app: &TestApp, operation: impl Future) -> bool {
    let events = app.fiscal_events().len();
    let mut operation = pin!(operation);
    std::future::poll_fn(|cx| match operation.as_mut().poll(cx) {
        Poll::Ready(_) => Poll::Ready(false),
        Poll::Pending if app.fiscal_events().len() > events => Poll::Ready(true),
        Poll::Pending => Poll::Pending,
    })
    .await
}

/// The answer came and the event is archived, but the till dies while it
/// prints or opens the drawer: the operator never saw the result and does
/// it again.
#[tokio::test]
async fn a_till_killed_once_the_event_is_archived_signs_nothing_twice() {
    let mut killed = Vec::new();
    let mut signed_twice = Vec::new();
    for (name, op) in ACTS {
        let (mut app, fdm) = setup().await;
        let printer = PrinterSink::start().await;
        app.set_printer(&printer.addr);
        let what = prepare(&app, name).await;
        let before = fdm.sent_op(op).len();
        if !killed_once_archived(&app, Box::pin(act(&app, &what))).await {
            continue;
        }
        killed.push(name);
        restart(&mut app);
        let again = act(&app, &what).await;
        if signed_since(&fdm, op, before) != 1 {
            signed_twice.push((name, again));
        }
    }
    // The operations that wait for the printer or the drawer after the
    // archive. The others answer as soon as they are archived: there is no
    // moment to die in.
    let waits: Vec<&str> = ACTS
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !["correction", "work in", "work out"].contains(name))
        .collect();
    assert_eq!(killed, waits);
    assert!(signed_twice.is_empty(), "{signed_twice:?}");
}

/// The printer never took the report the till died on: the retry signs
/// nothing and prints it.
#[tokio::test]
async fn what_the_dead_till_did_not_print_comes_out_with_the_retry() {
    let (mut app, fdm) = setup().await;
    let unplugged = PrinterSink::start().await;
    app.set_printer(&unplugged.addr);
    assert!(killed_once_archived(&app, do_generate_x_report(&app.state, OPERATOR.into())).await);
    restart(&mut app);
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    let again = do_generate_x_report(&app.state, OPERATOR.into())
        .await
        .unwrap();
    assert!(again.success, "{:?}", again.error);
    assert_eq!(signed_since(&fdm, "signReportTurnoverX", 0), 1);
    assert!(!printer.settle(1).await.is_empty(), "the report is printed");
}

/// The first one still prints and the same movement is entered again: its
/// operator is there to see both, so both are signed.
#[tokio::test]
async fn the_same_movement_while_the_first_one_still_prints_is_signed() {
    let (app, fdm) = setup().await;
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    let mut first = pin!(money(&app, 5_000, DrawerAfter::Kick));
    std::future::poll_fn(|cx| match first.as_mut().poll(cx) {
        Poll::Pending if app.fiscal_events().is_empty() => Poll::Pending,
        Poll::Pending => Poll::Ready(()),
        Poll::Ready(_) => panic!("the drawer kick takes a moment"),
    })
    .await;
    let second = money(&app, 5_000, DrawerAfter::Kick).await;
    assert!(second.success && !second.recovered);
    let first = first.await;
    assert!(first.success && !first.recovered);
    assert_eq!(signed_since(&fdm, "signMoneyInOut", 0), 2);
}

// ── The same thing meant twice ─────────────────────────────────────

/// Nothing was lost: the same movement again, at once or after a restart,
/// is a movement of its own, and so is each opening of the drawer.
#[tokio::test]
async fn the_same_movement_made_twice_on_purpose_is_signed_twice() {
    let (mut app, fdm) = setup().await;
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    for restarted in [false, false, true] {
        if restarted {
            restart(&mut app);
        }
        let done = money(&app, 5_000, DrawerAfter::Kick).await;
        assert!(done.success && !done.recovered, "{:?}", done.error);
        let opened = do_open_drawer_fiscal(&app.state, OPERATOR.into())
            .await
            .unwrap();
        assert!(opened.success && !opened.recovered, "{:?}", opened.error);
    }
    assert_eq!(signed_since(&fdm, "signMoneyInOut", 0), 3);
    assert_eq!(signed_since(&fdm, "signDrawerOpen", 0), 3);
    let _ = printer.settle(1).await;
    assert_eq!(printer.drawer_kicks(), 6);
}

/// One was lost, and two were meant: the first retry says it was done
/// already, the next one is the second movement. The till never swallows
/// one without saying so.
#[tokio::test]
async fn after_a_lost_movement_the_second_one_is_signed_when_asked_again() {
    for restarted in [false, true] {
        let (mut app, fdm) = setup().await;
        fdm.lose_first("signMoneyInOut");
        let lost = money(&app, 5_000, DrawerAfter::Leave).await;
        assert!(!lost.success);
        tick(&app).await;
        if restarted {
            restart(&mut app);
        }
        let retry = money(&app, 5_000, DrawerAfter::Leave).await;
        assert!(retry.success && retry.recovered, "said so on the screen");
        let second = money(&app, 5_000, DrawerAfter::Leave).await;
        assert!(second.success && !second.recovered);
        assert_eq!(signed_since(&fdm, "signMoneyInOut", 0), 2);
    }
}

/// A done operation never answers for the next one after a restart.
#[tokio::test]
async fn an_operation_shown_as_done_is_new_after_a_restart() {
    for name in ["money", "drawer", "copy", "x", "user x"] {
        let op = ACTS.iter().find(|(n, _)| *n == name).unwrap().1;
        let (mut app, fdm) = setup().await;
        let printer = PrinterSink::start().await;
        app.set_printer(&printer.addr);
        let what = prepare(&app, name).await;
        assert_eq!(act(&app, &what).await, Ok(()));
        restart(&mut app);
        assert_eq!(act(&app, &what).await, Ok(()));
        assert_eq!(signed_since(&fdm, op, 0), 2, "{name}");
    }
}

// ── A bad day ──────────────────────────────────────────────────────

/// A small generator, so that a failing day can be played again.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        // xorshift64
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % sides
    }
}

/// 120 operations with an answer broken one time in four, the cable pulled
/// and the till restarted now and then. The operator tries again until each
/// is done; the books are compared after every one.
async fn bad_day(seed: u64) {
    let mut dice = Dice(seed);
    let (mut app, fdm) = setup().await;
    let mut done = 0;
    for step in 0..120 {
        let fate = match dice.roll(16) {
            0 => Fate::LoseAnswer,
            1 => Fate::LoseRequest,
            2 => Fate::CutAnswer,
            3 => Fate::BadGateway,
            _ => Fate::Answer,
        };
        let one = std::sync::atomic::AtomicBool::new(true);
        fdm.rule(move |_, _| {
            if one.swap(false, std::sync::atomic::Ordering::SeqCst) {
                fate
            } else {
                Fate::Answer
            }
        });
        let unplugged = dice.roll(20) == 0;
        if unplugged {
            fdm.unplug().await;
        }
        let what = match dice.roll(6) {
            0 => Act::Money,
            1 => Act::Drawer,
            2 => Act::ReportX,
            _ => Act::Sale {
                order: app.order_of(i64::try_from(100 * (1 + dice.roll(50))).unwrap()),
            },
        };
        let mut tries = 0;
        while let Err(error) = act(&app, &what).await {
            tries += 1;
            assert!(tries < 4, "seed {seed}, step {step}, {what:?}: {error}");
            if unplugged && tries == 1 {
                fdm.plug().await;
            }
            match dice.roll(4) {
                0 => restart(&mut app),
                1 => {
                    let _ = close_overdue_day(&app.state).await;
                }
                _ => {}
            }
        }
        done += 1;
        if let Err(difference) = app.reconcile() {
            panic!("seed {seed}, step {step}, {what:?} after {fate:?}: {difference}");
        }
        assert_eq!(
            app.fiscal_events().len(),
            done,
            "seed {seed}, step {step}: {what:?} after {fate:?} is one event"
        );
    }
    let z = do_generate_z_report(&app.state, OPERATOR.into())
        .await
        .unwrap();
    assert!(z.success, "seed {seed}: {:?}", z.error);
}

#[tokio::test]
async fn a_day_of_broken_answers_signs_every_operation_once() {
    for seed in [1, 20_261_225, 98] {
        Box::pin(bad_day(seed)).await;
    }
}

/// Two orders and one lost answer: the sale tried again is its own, not
/// the other table's of the same amount.
#[tokio::test]
async fn a_lost_sale_never_answers_for_another_of_the_same_amount() {
    let (app, fdm) = setup().await;
    let (one, two) = (app.order_of(1_200), app.order_of(1_200));
    fdm.lose_first("signSale");
    let sell = |order| do_checkout(&app.state, order, CheckoutPaymentMethod::Cash);
    assert!(!sell(one).await.unwrap().success);
    let other = sell(two).await.unwrap();
    assert!(other.success && !other.recovered, "{:?}", other.error);
    let retry = sell(one).await.unwrap();
    assert!(retry.success && retry.recovered, "{:?}", retry.error);
    assert_eq!(signed_since(&fdm, "signSale", 0), 2);
}
