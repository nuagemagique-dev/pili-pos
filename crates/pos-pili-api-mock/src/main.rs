//! The fake pili-api, stand-alone (contract v1 and the `/mock/*` control
//! API, see the crate's documentation), for the real-binary online
//! orders end to end (`scripts/e2e_online_orders.sh`).
//!
//! ```text
//! pos-pili-api-mock [--listen 127.0.0.1:3001] [--token-file <file>]
//! pos-pili-api-mock seed-menu <pos.db>
//! ```
//!
//! The token file holds the bearer token the POS must send (whitespace
//! trimmed); without one the token is `pos_pili_api_mock::POS_TOKEN`.
//! `seed-menu` puts the seed catalog on a migrated POS database (the
//! products the template orders carry) and exits.
#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a standalone tool: the console is its output"
)]

use std::process::ExitCode;

const USAGE: &str =
    "usage: pos-pili-api-mock [--listen <addr>] [--token-file <file>] | seed-menu <pos.db>";

#[tokio::main]
async fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("pos-pili-api-mock: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn run(args: Vec<String>) -> Result<(), String> {
    if args.first().map(String::as_str) == Some("seed-menu") {
        let [_, db] = args.as_slice() else {
            return Err(USAGE.to_string());
        };
        let mut db = rusqlite::Connection::open(db).map_err(|e| format!("{db}: {e}"))?;
        pos_pili_api_mock::seed_menu_on(&mut db)?;
        println!("seed menu applied");
        return Ok(());
    }
    let mut listen = "127.0.0.1:3001".to_string();
    let mut token = pos_pili_api_mock::POS_TOKEN.to_string();
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let value = rest.next().ok_or(USAGE)?;
        match flag.as_str() {
            "--listen" => listen.clone_from(value),
            "--token-file" => {
                token = std::fs::read_to_string(value)
                    .map_err(|e| format!("{value}: {e}"))?
                    .trim()
                    .to_string();
                if token.is_empty() {
                    return Err(format!("{value}: empty token"));
                }
            }
            _ => return Err(USAGE.to_string()),
        }
    }
    let listener = tokio::net::TcpListener::bind(&listen)
        .await
        .map_err(|e| format!("{listen}: {e}"))?;
    println!("Fake pili-api listening on http://{listen} (control API under /mock/)");
    pos_pili_api_mock::serve(listener, &token)
        .await
        .map_err(|e| e.to_string())
}
