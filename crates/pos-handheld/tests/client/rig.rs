//! One handheld: its directory, its key store, its client and its payment
//! app. Killing the client is dropping it without `shutdown`.

use std::io::Write;
use std::sync::{Arc, Mutex, OnceLock};

use pos_handheld::*;

pub(crate) use crate::device::*;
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
