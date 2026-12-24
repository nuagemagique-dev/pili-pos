//! What a call can fail with, and the codes this crate adds to those of the
//! protocol (`pos_lan_types::codes`).

use std::collections::HashMap;

use pos_lan_types::{ErrorBody, codes};

/// The codes of [`HandheldError::Local`]. Each has a text in the app; the
/// ones marked "app" are drawn by Kotlin, never by this crate.
pub mod local {
    /// The text key of [`super::HandheldError::Offline`].
    pub const OFFLINE: &str = "offline";
    pub const QR_INVALID: &str = "qr_invalid";
    pub const QR_VERSION: &str = "qr_version";
    /// The draft is being sent, or its send is not confirmed.
    pub const DRAFT_LOCKED: &str = "draft_locked";
    pub const DRAFT_EMPTY: &str = "draft_empty";
    /// Another payment of this device is not finished.
    pub const PAYMENT_OPEN: &str = "payment_open";
    /// Not possible in the payment's state (already launched, for instance).
    pub const PAYMENT_STATE: &str = "payment_state";
    /// App: the payment app is not installed. Check before `payment_launch`.
    pub const PAYMENT_APP_MISSING: &str = "payment_app_missing";
    /// App: printer states, given to `print_failed`.
    pub const PRINT_NO_PAPER: &str = "print_no_paper";
    pub const PRINT_COVER_OPEN: &str = "print_cover_open";
    pub const PRINT_OVERHEATED: &str = "print_overheated";
    pub const PRINT_UNAVAILABLE: &str = "print_unavailable";
    /// The till printed this ticket already: the job is gone.
    pub const PRINT_ALREADY_DONE: &str = "print_already_done";
    /// The database or the key store of the device failed.
    pub const STORAGE: &str = "storage";
    pub const NOT_PAIRED: &str = "not_paired";
    pub const LOGIN_REQUIRED: &str = "login_required";

    pub const ALL: &[&str] = &[
        OFFLINE,
        QR_INVALID,
        QR_VERSION,
        DRAFT_LOCKED,
        DRAFT_EMPTY,
        PAYMENT_OPEN,
        PAYMENT_STATE,
        PAYMENT_APP_MISSING,
        PRINT_NO_PAPER,
        PRINT_COVER_OPEN,
        PRINT_OVERHEATED,
        PRINT_UNAVAILABLE,
        PRINT_ALREADY_DONE,
        STORAGE,
        NOT_PAIRED,
        LOGIN_REQUIRED,
    ];
}

/// The code of [`crate::PaymentView::message`] for a declined card. The
/// payment app's own text, in English or a bare number, goes to the log.
pub const PAYMENT_DECLINED: &str = "payment_declined";

/// A refusal the screen translates: a code and its values.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct ErrorView {
    pub code: String,
    pub params: HashMap<String, String>,
}

impl ErrorView {
    pub(crate) fn new(code: &str) -> Self {
        Self {
            code: code.to_owned(),
            params: HashMap::new(),
        }
    }

    pub(crate) fn with(mut self, name: &str, value: impl std::fmt::Display) -> Self {
        self.params.insert(name.to_owned(), value.to_string());
        self
    }
}

impl From<ErrorBody> for ErrorView {
    fn from(body: ErrorBody) -> Self {
        Self {
            code: body.code,
            params: body.params.into_iter().collect(),
        }
    }
}

/// Kotlin sees `HandheldException` (sealed, one subclass per variant).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum HandheldError {
    /// No answer from the till. A write may still have happened there.
    #[error("no answer from the till")]
    Offline,
    /// The till refuses, or this crate does by the same rule before asking
    /// (a missing option, a sold-out product).
    #[error("refused: {}", .error.code)]
    Server { error: ErrorView },
    /// A code of [`local`], or `internal` for a bug.
    #[error("{code}")]
    Local { code: String },
    /// [`crate::HandheldClient::shutdown`] was called.
    #[error("client closed")]
    Closed,
}

impl HandheldError {
    pub(crate) fn local(code: &str) -> Self {
        Self::Local {
            code: code.to_owned(),
        }
    }

    pub(crate) fn refused(code: &str) -> Self {
        Self::Server {
            error: ErrorView::new(code),
        }
    }

    /// The till's code, `None` for the other errors.
    pub(crate) fn code(&self) -> Option<&str> {
        match self {
            Self::Server { error } => Some(&error.code),
            _ => None,
        }
    }

    /// Whether a write that failed like this may have happened all the same.
    pub(crate) fn is_uncertain(&self) -> bool {
        match self {
            Self::Offline | Self::Closed => true,
            Self::Server { error } => matches!(error.code.as_str(), codes::INTERNAL | codes::FDM),
            Self::Local { .. } => false,
        }
    }
}

impl From<rusqlite::Error> for HandheldError {
    fn from(error: rusqlite::Error) -> Self {
        tracing::error!(%error, "handheld database");
        Self::local(local::STORAGE)
    }
}

/// The stored JSON is ours: a failure is a bug or a damaged file.
impl From<serde_json::Error> for HandheldError {
    fn from(error: serde_json::Error) -> Self {
        // The position only: the text of the error can quote the value.
        tracing::error!(line = error.line(), column = error.column(), "stored json");
        Self::local(local::STORAGE)
    }
}

/// What the device's key store can fail with.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum SecretError {
    #[error("key store: {detail}")]
    Failed { detail: String },
}

/// A Kotlin exception that is not a `SecretException`.
impl From<uniffi::UnexpectedUniFFICallbackError> for SecretError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed {
            detail: error.reason,
        }
    }
}

/// Seals the device token with a key that never leaves the device (Android
/// Keystore, AES-GCM).
#[uniffi::export(with_foreign)]
pub trait SecretStore: Send + Sync {
    fn seal(&self, plain: Vec<u8>) -> Result<Vec<u8>, SecretError>;
    fn open(&self, sealed: Vec<u8>) -> Result<Vec<u8>, SecretError>;
}
