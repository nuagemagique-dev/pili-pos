//! One handheld: its directory, its key store, its client and its payment
//! app. Killing the client is dropping it without `shutdown`.

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use pos_handheld::*;

use crate::till::{PIN, Till};

/// Everything every test of this binary logged.
#[derive(Clone, Default)]
pub(crate) struct Log(Arc<Mutex<Vec<u8>>>);

impl Log {
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The global log, at the most talkative level, HTTP and TLS crates included.
pub(crate) fn log() -> &'static Log {
    static LOG: OnceLock<Log> = OnceLock::new();
    LOG.get_or_init(|| {
        let log = Log::default();
        let writer = log.clone();
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .init();
        log
    })
}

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
    }
}

pub(crate) struct Rig {
    pub(crate) till: Arc<Till>,
    pub(crate) dir: tempfile::TempDir,
    pub(crate) keys: Arc<Keys>,
    pub(crate) timings: Timings,
    pub(crate) hardware_id: Option<String>,
    client: Option<Arc<HandheldClient>>,
}

impl Rig {
    /// An unpaired client and its till.
    pub(crate) async fn unpaired() -> Self {
        Self::with(Till::start().await)
    }

    pub(crate) fn with(till: Arc<Till>) -> Self {
        log();
        let mut rig = Self {
            till,
            dir: tempfile::tempdir().unwrap(),
            keys: Arc::default(),
            timings: timings(),
            hardware_id: Some("V3H-0001".to_owned()),
            client: None,
        };
        rig.open();
        rig
    }

    /// Paired, logged in, with the menu.
    pub(crate) async fn ready() -> Self {
        let rig = Self::unpaired().await;
        rig.client().pair(rig.till.qr(), None).await.unwrap();
        rig.log_in().await;
        rig
    }

    pub(crate) async fn log_in(&self) {
        let staff = self.client().staff().await.unwrap();
        let id = staff[0].staff_id.clone();
        self.client().login(id, PIN.to_owned()).await.unwrap();
        self.client().menu().await.unwrap();
    }

    pub(crate) fn try_open(&self) -> Result<Arc<HandheldClient>, HandheldError> {
        let keys: Arc<Keys> = Arc::clone(&self.keys);
        HandheldClient::open_with(
            self.dir.path().to_str().unwrap(),
            keys,
            DeviceInfo {
                hardware_id: self.hardware_id.clone(),
                model: "V3H".to_owned(),
                app_version: "1.0.0".to_owned(),
            },
            self.timings,
        )
    }

    pub(crate) fn open(&mut self) {
        self.client = Some(self.try_open().unwrap());
    }

    /// The process dies.
    pub(crate) fn kill(&mut self) {
        let client = self.client.take().unwrap();
        assert_eq!(Arc::strong_count(&client), 1, "somebody still uses it");
        drop(client);
    }

    /// The process dies and the app is started again; nobody is logged in.
    pub(crate) fn restart(&mut self) {
        self.kill();
        self.open();
    }

    pub(crate) fn client(&self) -> &Arc<HandheldClient> {
        self.client.as_ref().unwrap()
    }

    /// The bytes of the database files; the client must be gone.
    pub(crate) fn database(&self) -> Vec<u8> {
        // Opened once more, so that the last client has let go of the file.
        drop(self.try_open().unwrap());
        let mut bytes = Vec::new();
        for file in std::fs::read_dir(self.dir.path()).unwrap() {
            // SQLite may still be removing its journal.
            bytes.extend(std::fs::read(file.unwrap().path()).unwrap_or_default());
        }
        bytes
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
