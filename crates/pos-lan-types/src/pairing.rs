//! The pairing QR code: `PILI1:` + base64url of the JSON.

use std::fmt;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::{PROTOCOL, decode_token, encode_token};

const PREFIX: &str = "PILI1:";
/// Longer than any code the till makes, far below what a QR code can hold.
const TEXT_MAX: usize = 2048;
const ADDRESSES_MAX: usize = 4;
const SECRET_BYTES: usize = 16;
const FINGERPRINT_CHARS: usize = 64;

/// What the till's QR code says.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingCode {
    /// [`PROTOCOL`].
    pub v: u32,
    /// IP addresses of the till, most likely first, at most 4.
    pub addresses: Vec<String>,
    pub port: u16,
    /// Lowercase hex SHA-256 of the certificate DER.
    pub fingerprint: String,
    /// Single-use secret: base64url, 16 bytes.
    pub secret: String,
    pub till_name: String,
}

impl fmt::Debug for PairingCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingCode")
            .field("v", &self.v)
            .field("addresses", &self.addresses)
            .field("port", &self.port)
            .field("fingerprint", &self.fingerprint)
            .field("secret", &"***")
            .field("till_name", &self.till_name)
            .finish()
    }
}

/// Why a scanned text is not a usable pairing code. Never quotes the text:
/// it holds the secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PairingCodeError {
    /// Another QR code (no `PILI1:` prefix).
    #[error("not a pairing code")]
    NotAPairingCode,
    /// A till that speaks another protocol version.
    #[error("pairing code of protocol version {0}")]
    Version(u32),
    /// The text, a list or a field has not the expected length.
    #[error("pairing code of the wrong length")]
    Length,
    #[error("malformed pairing code")]
    Malformed,
}

/// Read first, so a code of another version is refused as such even when
/// its other fields changed.
#[derive(Deserialize)]
struct Version {
    v: u32,
}

impl PairingCode {
    /// The text of the QR code.
    pub fn encode(&self) -> String {
        let json = serde_json::to_vec(self).expect("strings and numbers always serialize");
        format!("{PREFIX}{}", encode_token(&json))
    }

    /// Read a scanned text and check every field.
    pub fn decode(text: &str) -> Result<Self, PairingCodeError> {
        let text = text.trim();
        let body = text
            .strip_prefix(PREFIX)
            .ok_or(PairingCodeError::NotAPairingCode)?;
        if text.len() > TEXT_MAX {
            return Err(PairingCodeError::Length);
        }
        let json = decode_token(body).ok_or(PairingCodeError::Malformed)?;
        let version: Version =
            serde_json::from_slice(&json).map_err(|_| PairingCodeError::Malformed)?;
        if version.v != PROTOCOL {
            return Err(PairingCodeError::Version(version.v));
        }
        let code: Self = serde_json::from_slice(&json).map_err(|_| PairingCodeError::Malformed)?;
        code.check()?;
        Ok(code)
    }

    fn check(&self) -> Result<(), PairingCodeError> {
        if self.addresses.is_empty()
            || self.addresses.len() > ADDRESSES_MAX
            || self.fingerprint.len() != FINGERPRINT_CHARS
        {
            return Err(PairingCodeError::Length);
        }
        let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        if self.port == 0
            || !self.fingerprint.bytes().all(hex)
            || self.addresses.iter().any(|a| a.parse::<IpAddr>().is_err())
        {
            return Err(PairingCodeError::Malformed);
        }
        match decode_token(&self.secret) {
            None => Err(PairingCodeError::Malformed),
            Some(secret) if secret.len() != SECRET_BYTES => Err(PairingCodeError::Length),
            Some(_) => Ok(()),
        }
    }
}
