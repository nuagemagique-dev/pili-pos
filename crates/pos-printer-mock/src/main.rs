#![expect(
    clippy::print_stdout,
    clippy::unwrap_used,
    reason = "a standalone tool: the console is its output and a bind failure ends it"
)]

use pos_printer_mock::Port;

#[tokio::main]
async fn main() {
    let port = std::env::var("PORT").unwrap_or_else(|_| "9100".to_string());
    let http_port = std::env::var("HTTP_PORT").unwrap_or_else(|_| "9180".to_string());
    let printer = pos_printer_mock::Printer::from_env();

    let addr = format!("0.0.0.0:{port}").parse().unwrap();
    pos_printer_mock::bind(addr, std::sync::Arc::clone(&printer))
        .await
        .unwrap();
    // The encrypted ports; 0 leaves one out, as on a printer without it.
    for (key, default, kind) in [
        ("TLS_PORT", "9143", Port::Tls),
        ("EPOS_PORT", "9443", Port::Epos),
    ] {
        let port = std::env::var(key).unwrap_or_else(|_| default.to_string());
        if port != "0" {
            let addr = format!("0.0.0.0:{port}").parse().unwrap();
            pos_printer_mock::bind_port(addr, std::sync::Arc::clone(&printer), kind)
                .await
                .unwrap();
            println!("{kind:?} port on 127.0.0.1:{port}");
        }
    }
    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{http_port}"))
        .await
        .unwrap();
    println!("Mock printer on 127.0.0.1:{port} (printer_address in pos.json)");
    println!("Jobs and states on http://localhost:{http_port}/");
    println!("Press Ctrl+C to stop");
    axum::serve(listener, pos_printer_mock::http_app(printer))
        .await
        .unwrap();
}
