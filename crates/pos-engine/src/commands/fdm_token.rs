//! The bearer token of the FDM, entered by a manager in the settings.
//!
//! An FDM refuses every request without its token. The installation bundle
//! brings one (`fdm_token_file`); this is the other way, for a terminal in
//! use whose FDM gets a token, or a new one.
//!
//! The entered token is the file [`TOKEN_FILE`] of the data directory (mode
//! 0600), beside the database and not in it, so it is in no backup and no
//! export. It is never given back: the screen only learns that there is one,
//! since when and by whom. Every change is a row of the append-only
//! `owner_settings_log` (key [`KEY_FDM_TOKEN`]: who and when, never the token).
//!
//! It wins over the token of the installation until a bundle with another
//! token is installed ([`apply`]); the same bundle installed again changes
//! nothing.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use pos_core::config::PosConfig;
use pos_db::queries::{owner_settings, users};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::commands::access::{self, Access};
use crate::commands::errors;
use crate::commands::owner_settings as typed;
use crate::state::AppState;

/// The entered token, in the data directory.
pub const TOKEN_FILE: &str = "fdm-token";
/// The SHA-256 of the token the installation had when one was entered.
const REPLACED_FILE: &str = "fdm-token.replaced";
/// The key of the changes in the owner settings store.
pub const KEY_FDM_TOKEN: &str = "fdm_token";

/// What a header can carry (`token68`, RFC 6750), within these lengths.
const MIN_CHARS: usize = 16;
const MAX_CHARS: usize = 256;

/// What the store and its log keep of a change.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    /// `entered` or `installation`.
    source: String,
    /// When, to the microsecond: two changes are never the same document.
    at: String,
}

/// What the settings screen shows of the token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FdmTokenState {
    /// The requests carry a token.
    pub present: bool,
    /// It was entered on this terminal (else the installation brought it).
    pub entered: bool,
    /// When it was entered (UTC, `YYYY-MM-DD HH:MM:SS`).
    pub changed_at: Option<String>,
    /// Who entered it.
    pub changed_by: Option<String>,
}

fn is_valid(token: &str) -> bool {
    (MIN_CHARS..=MAX_CHARS).contains(&token.len())
        && token
            .trim_end_matches('=')
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~+/".contains(&b))
}

/// The digest of the token in this file; `None` when there is none to read.
fn digest_of(path: Option<&str>) -> Option<String> {
    let raw = fs::read_to_string(path?).ok()?;
    let token = raw.trim();
    (!token.is_empty()).then(|| hex::encode(Sha256::digest(token)))
}

/// Write `content` beside `path`, readable by this program only.
fn stage(path: &Path, content: &str) -> std::io::Result<PathBuf> {
    let staged = path.with_extension("tmp");
    let _ = fs::remove_file(&staged);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&staged)?;
    file.write_all(content.as_bytes())?;
    file.sync_all()?;
    Ok(staged)
}

fn change(source: &str) -> Change {
    Change {
        source: source.to_string(),
        at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
    }
}

/// At opening: point `config` at the entered token, unless the installation
/// has another token than the one it replaced. That one then wins, and the
/// entered one is deleted and the change logged.
pub fn apply(config: &mut PosConfig, data_dir: &Path, db: &Connection) {
    let file = data_dir.join(TOKEN_FILE);
    if !file.exists() {
        return;
    }
    let installed = digest_of(config.fdm_token_file.as_deref());
    let replaced = fs::read_to_string(data_dir.join(REPLACED_FILE)).unwrap_or_default();
    if installed.is_some_and(|digest| digest != replaced.trim()) {
        tracing::info!("the installation brings another FDM token: the entered one is dropped");
        if let Err(e) = fs::remove_file(&file) {
            tracing::error!(%e, "the entered FDM token could not be deleted");
        }
        if let Err(e) = typed::set(db, KEY_FDM_TOKEN, &change("installation"), None) {
            tracing::error!(%e, "the change of the FDM token could not be logged");
        }
        return;
    }
    config.fdm_token_file = Some(file.to_string_lossy().into_owned());
}

fn current(state: &AppState) -> Result<FdmTokenState, String> {
    let path = state
        .config
        .lock()
        .map_err(errors::internal)?
        .fdm_token_file
        .clone();
    let entered =
        path.as_deref().map(Path::new) == Some(state.paths.data_dir.join(TOKEN_FILE).as_path());
    let present = digest_of(path.as_deref()).is_some();
    let db = state.db.lock().map_err(errors::internal)?;
    let last = owner_settings::history(&db, KEY_FDM_TOKEN, 1)
        .map_err(errors::internal)?
        .into_iter()
        .next()
        .filter(|_| entered);
    let changed_by = last
        .as_ref()
        .and_then(|change| change.changed_by.as_deref())
        .and_then(|insz| users::get_user(&db, insz).ok().flatten())
        .map(|user| user.name);
    Ok(FdmTokenState {
        present,
        entered,
        changed_at: last.map(|change| change.changed_at),
        changed_by,
    })
}

/// Whether there is a token, since when and by whom; managers only.
pub fn do_get_fdm_token_state(state: &AppState) -> Result<FdmTokenState, String> {
    access::operator(state, Access::Admin)?;
    current(state)
}

/// Store the token the FDM asks for; managers only. In force at the next
/// request. The spaces around it are dropped (`fdm_token_invalid` for what a
/// header cannot carry); neither the errors nor the log repeat it.
pub fn do_set_fdm_token(state: &AppState, token: &str) -> Result<FdmTokenState, String> {
    let operator = access::operator(state, Access::Admin)?;
    let token = token.trim();
    if !is_valid(token) {
        return Err(errors::FDM_TOKEN_INVALID.to_string());
    }
    let dir = &state.paths.data_dir;
    let file = dir.join(TOKEN_FILE);
    {
        // One change at a time: the lock of the database is held throughout.
        let db = state.db.lock().map_err(errors::internal)?;
        let mut config = state.config.lock().map_err(errors::internal)?;
        let path = file.to_string_lossy().into_owned();
        // The first entry replaces the token of the installation; a later one
        // replaces an entered token, and the installation's is still the same.
        if config.fdm_token_file.as_ref() != Some(&path) {
            let installed = digest_of(config.fdm_token_file.as_deref()).unwrap_or_default();
            let replaced = dir.join(REPLACED_FILE);
            fs::write(&replaced, installed).map_err(errors::internal)?;
        }
        let staged = stage(&file, token).map_err(errors::internal)?;
        // Logged before it is in force: no change without its row.
        typed::set(&db, KEY_FDM_TOKEN, &change("entered"), Some(&operator.insz))?;
        fs::rename(&staged, &file).map_err(errors::internal)?;
        config.fdm_token_file = Some(path);
    }
    // The next status asks the FDM again, with this token.
    if let Ok(mut cache) = state.fdm_status_cache.lock() {
        *cache = None;
    }
    current(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_what_a_header_can_carry() {
        assert!(is_valid("abcd-efgh-jkmn-pqrs-abcd-efgh-jkmn-pqrs"));
        assert!(is_valid("QWxhZGRpbjpvcGVuIHNlc2FtZQ=="));
        for wrong in [
            "",
            "short",
            "with a space in the token",
            "déjà-vu-déjà-vu-déjà",
            "line\nbreak-in-the-token",
        ] {
            assert!(!is_valid(wrong), "{wrong:?}");
        }
        assert!(!is_valid(&"a".repeat(MAX_CHARS + 1)));
    }
}
