//! What both test binaries need of one handheld: its key store, its delays
//! and its payment app.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use pos_handheld::*;

/// "Seals" by flipping every bit.
#[derive(Default)]
pub(crate) struct Keys {
    pub(crate) broken: AtomicBool,
    /// Fail with a bug instead of an error.
    pub(crate) panics: AtomicBool,
}

impl Keys {
    fn bug(&self) {
        assert!(!self.panics.load(Ordering::SeqCst), "deliberate panic");
    }
}

impl SecretStore for Keys {
    fn seal(&self, plain: Vec<u8>) -> Result<Vec<u8>, SecretError> {
        self.bug();
        self.open(plain)
    }
    fn open(&self, sealed: Vec<u8>) -> Result<Vec<u8>, SecretError> {
        if self.broken.load(Ordering::SeqCst) {
            return Err(SecretError::Failed {
                detail: "key invalidated".to_owned(),
            });
        }
        Ok(sealed.iter().map(|b| !b).collect())
    }
}

/// The delays of the tests: every loop within a fraction of a second.
pub(crate) fn timings() -> Timings {
    Timings {
        connect: Duration::from_secs(2),
        read: Duration::from_secs(3),
        slow: Duration::from_secs(3),
        changes: Duration::from_secs(5),
        retry_first: Duration::from_millis(50),
        retry_max: Duration::from_millis(200),
        resend_every: Duration::from_millis(100),
        resend_window: Duration::from_mins(5),
        reconnect: Duration::from_millis(50),
        ready_fresh: Duration::from_mins(1),
    }
}

/// Wait until `what` holds, at most 10 s.
pub(crate) async fn eventually(name: &str, mut what: impl FnMut() -> bool) {
    for _ in 0..1000 {
        if what() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never happened: {name}");
}

/// Read events until `wanted` comes.
pub(crate) async fn event(
    client: &HandheldClient,
    wanted: impl Fn(&ClientEvent) -> bool,
) -> ClientEvent {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let event = client.next_event().await;
            if wanted(&event) {
                return event;
            }
        }
    })
    .await
    .expect("the event never came")
}

pub(crate) fn code<T: std::fmt::Debug>(result: Result<T, HandheldError>) -> String {
    match result.unwrap_err() {
        HandheldError::Offline => "offline".to_owned(),
        HandheldError::Closed => "closed".to_owned(),
        HandheldError::Local { code } => code,
        HandheldError::Server { error } => error.code,
    }
}

/// What the tester taps in the payment app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tap {
    Approve,
    Decline,
    Cancel,
}

/// The simulated payment app: it outlives the client and remembers what it
/// did by session, as the real one does.
#[derive(Debug, Default)]
pub(crate) struct PaymentApp {
    done: HashMap<String, (HashMap<String, String>, Tap)>,
}

/// What Android hands over: nothing when the app returned no intent.
pub(crate) type Extras = Option<HashMap<String, String>>;

#[expect(clippy::unnecessary_wraps, reason = "the type Android hands over")]
impl PaymentApp {
    /// Open the app for a charge. A second charge of a session is the bug
    /// everything here exists to prevent.
    pub(crate) fn charge(&mut self, launch: &AppLaunch, tap: Tap) -> Extras {
        assert_eq!(launch.extras["SIM_KIND"], "charge");
        let session = launch.extras["SIM_SESSION"].clone();
        let before = self
            .done
            .insert(session.clone(), (launch.extras.clone(), tap));
        assert_eq!(before, None, "charged twice");
        Some(self.answer(&session))
    }

    pub(crate) fn recover(&self, launch: &AppLaunch) -> Extras {
        assert_eq!(launch.extras["SIM_KIND"], "recover");
        Some(self.answer(&launch.extras["SIM_SESSION"]))
    }

    pub(crate) fn charges(&self) -> usize {
        self.done.len()
    }

    fn answer(&self, session: &str) -> HashMap<String, String> {
        let Some((asked, tap)) = self.done.get(session) else {
            return HashMap::from([("SIM_RESULT".to_owned(), "unknown".to_owned())]);
        };
        let result = match tap {
            Tap::Approve => "approved",
            Tap::Decline => "declined",
            Tap::Cancel => "cancelled",
        };
        HashMap::from([
            ("SIM_RESULT".to_owned(), result.to_owned()),
            ("SIM_REFERENCE".to_owned(), asked["SIM_REFERENCE"].clone()),
            ("SIM_AMOUNT".to_owned(), asked["SIM_AMOUNT"].clone()),
            ("SIM_BRAND".to_owned(), "Visa".to_owned()),
        ])
    }
}
