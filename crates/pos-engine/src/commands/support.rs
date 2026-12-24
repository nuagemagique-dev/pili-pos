//! Remote support session (`RustDesk`), started from the POS by a manager.
//!
//! The kiosk runs no remote-access service. When the manager needs the
//! technician, they start a session from Settings: their PIN is asked
//! again, `RustDesk` is started (the program the shell hands to the engine as
//! `EngineConfig::support_program`; on Linux
//! `/opt/pili-pos/rustdesk/AppRun`, installed by
//! `deploy/provision/provision.sh`), and its window shows
//! the ID and one-time password the manager reads to the technician by
//! phone. The session outlives a logout, so the technician can keep
//! working at the login screen. It ends when anyone stops it (no login
//! needed), when `RustDesk` exits, or after [`MAX_SESSION`]. Every screen,
//! the login screen included, shows a banner while it runs, so the
//! staff know someone is connected. The log records the role of who
//! stopped it, never a name or an INSZ.
//!
//! On Android the shell starts `RustDesk` itself, because it is another
//! app ([`SupportProgram::Shell`]): the engine checks the PIN, keeps the
//! session and its time limit, and the shell opens the app when a
//! session starts and closes it when the session is over.
//!
//! Only one session at a time. The program is started with a private
//! `HOME` under the service's runtime directory, so nothing it writes
//! survives a restart.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

use chrono::{DateTime, TimeDelta, Utc};
use serde::Serialize;

use pos_core::user::UserRole;

use crate::commands::access::{self, Access};
use crate::commands::errors;
use crate::state::AppState;

/// A session is ended this long after it started.
pub const MAX_SESSION: TimeDelta = TimeDelta::hours(2);

/// How remote support is started on this terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SupportProgram {
    /// A program the engine starts and stops (Linux).
    Process(PathBuf),
    /// An app the shell opens and closes (Android). The engine only
    /// keeps the session; the shell follows it.
    Shell,
}

#[derive(Debug)]
struct Session {
    /// `None` when the shell runs the app.
    child: Option<Child>,
    started_by: String,
    started_at: DateTime<Utc>,
}

impl Session {
    fn end(mut self, reason: &str, by: Option<UserRole>) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        tracing::warn!(reason, by = ?by, "remote support session stopped");
    }
}

/// The remote support program and its running session, if any.
#[derive(Debug)]
pub struct SupportState {
    program: Mutex<Option<SupportProgram>>,
    session: Mutex<Option<Session>>,
}

impl SupportState {
    /// No remote support on this terminal.
    pub fn disabled() -> Self {
        Self::with_program(None)
    }

    /// The given program, when the shell found one (`None`: no remote
    /// support on this terminal).
    pub fn with_program(program: Option<SupportProgram>) -> Self {
        Self {
            program: Mutex::new(program),
            session: Mutex::new(None),
        }
    }

    /// The program a session would start, when there is one.
    pub fn program(&self) -> Option<SupportProgram> {
        self.program.lock().ok().and_then(|p| p.clone())
    }

    /// Replace the program (tests).
    pub fn set_program(&self, program: Option<SupportProgram>) {
        if let Ok(mut current) = self.program.lock() {
            *current = program;
        }
    }

    /// Whether a session is held, without reaping an expired one (tests).
    pub fn holds_session(&self) -> bool {
        self.session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }

    /// Move the running session's start back by `by` (tests).
    pub fn age_session(&self, by: TimeDelta) {
        if let Ok(mut session) = self.session.lock()
            && let Some(s) = session.as_mut()
        {
            s.started_at -= by;
        }
    }
}

impl Drop for SupportState {
    fn drop(&mut self) {
        if let Ok(session) = self.session.get_mut()
            && let Some(session) = session.take()
        {
            session.end("shutdown", None);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupportStatus {
    /// `RustDesk` is installed on this terminal.
    pub available: bool,
    pub running: bool,
    /// Name of the manager who started the running session.
    pub started_by: Option<String>,
    /// RFC 3339, UTC.
    pub started_at: Option<String>,
}

/// Directory given to `RustDesk` as `HOME`: under the service's runtime
/// directory (`RuntimeDirectory=pili-pos`, wiped at stop), else the
/// system temporary directory.
fn support_home() -> PathBuf {
    std::env::var_os("RUNTIME_DIRECTORY")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("pili-pos-support")
}

/// Forget a session whose program has exited; end one past
/// [`MAX_SESSION`].
fn reap(session: &mut Option<Session>) {
    let Some(s) = session.as_mut() else { return };
    let exited = s
        .child
        .as_mut()
        .is_some_and(|child| !matches!(child.try_wait(), Ok(None)));
    let expired = Utc::now() - s.started_at >= MAX_SESSION;
    if !(exited || expired) {
        return;
    }
    if let Some(s) = session.take() {
        if exited {
            tracing::info!("remote support ended by the program");
        } else {
            s.end("time limit", None);
        }
    }
}

/// End the session if it is past [`MAX_SESSION`] or its program exited.
/// Called by the background loop every `EngineTimers::support_reap`.
pub fn reap_expired(state: &AppState) {
    let mut session = state
        .support
        .session
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    reap(&mut session);
}

fn status_of(support: &SupportState, session: Option<&Session>) -> SupportStatus {
    let available = support.program.lock().is_ok_and(|p| p.is_some());
    SupportStatus {
        available,
        running: session.is_some(),
        started_by: session.map(|s| s.started_by.clone()),
        started_at: session.map(|s| s.started_at.to_rfc3339()),
    }
}

/// Anyone logged in may see whether a session runs (the banner).
pub fn do_remote_support_status(state: &AppState) -> Result<SupportStatus, String> {
    access::operator(state, Access::Staff)?;
    let mut session = state.support.session.lock().map_err(errors::internal)?;
    reap(&mut session);
    Ok(status_of(&state.support, session.as_ref()))
}

/// Whether a session runs, without who started it: for the login
/// screen, where nobody is logged in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupportRunning {
    pub running: bool,
    /// RFC 3339, UTC.
    pub started_at: Option<String>,
}

pub fn do_remote_support_running(state: &AppState) -> Result<SupportRunning, String> {
    let mut session = state.support.session.lock().map_err(errors::internal)?;
    reap(&mut session);
    Ok(SupportRunning {
        running: session.is_some(),
        started_at: session.as_ref().map(|s| s.started_at.to_rfc3339()),
    })
}

/// Start a session: the logged-in manager, confirmed by their PIN.
pub fn do_start_remote_support(
    state: &AppState,
    insz: String,
    pin: String,
) -> Result<SupportStatus, String> {
    let operator = access::confirmed_operator(state, &insz, &pin, Access::Admin)?;
    let program = state
        .support
        .program
        .lock()
        .map_err(errors::internal)?
        .clone()
        .ok_or_else(|| errors::SUPPORT_UNAVAILABLE.to_string())?;

    let mut session = state.support.session.lock().map_err(errors::internal)?;
    reap(&mut session);
    if session.is_some() {
        return Err(errors::SUPPORT_RUNNING.to_string());
    }
    let child = match program {
        SupportProgram::Process(program) => Some(spawn(&program)?),
        SupportProgram::Shell => None,
    };
    tracing::warn!(
        role = ?operator.role,
        pid = child.as_ref().map(Child::id),
        "remote support session started"
    );
    *session = Some(Session {
        child,
        started_by: operator.name,
        started_at: Utc::now(),
    });
    Ok(status_of(&state.support, session.as_ref()))
}

/// Start `program` with a private `HOME`.
fn spawn(program: &Path) -> Result<Child, String> {
    let home = support_home();
    std::fs::create_dir_all(&home)
        .map_err(|e| errors::coded(errors::SUPPORT_START_FAILED, &[("detail", &e)]))?;
    Command::new(program)
        .env("HOME", &home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            tracing::error!(%e, program = %program.display(), "remote support did not start");
            errors::coded(errors::SUPPORT_START_FAILED, &[("detail", &e)])
        })
}

/// End the session. Anyone may, logged in or not: stopping is always
/// safe. Stopping when none runs is not an error.
pub fn do_stop_remote_support(state: &AppState) -> Result<SupportStatus, String> {
    let operator = access::operator(state, Access::Staff).ok();
    let mut session = state.support.session.lock().map_err(errors::internal)?;
    if let Some(s) = session.take() {
        s.end("stopped", operator.as_ref().map(|o| o.role));
    }
    Ok(status_of(&state.support, session.as_ref()))
}
