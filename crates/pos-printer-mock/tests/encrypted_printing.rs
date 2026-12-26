//! The POS against a printer with Epson's Secure Printing, by each way in.

#![expect(clippy::unwrap_used, reason = "tests")]

use std::sync::Arc;
use std::time::Duration;

use pos_print::lane::Ports;
use pos_print::transport::{TcpPrinter, TransportError};
use pos_printer_mock::{Control, Job, Paper, Port, Printer, bind_port};

const RECEIPT: &[u8] = b"\x1B@Bonjour\nTotal 12,00\n";

const SECURE: Control = Control {
    paper: Paper::Ok,
    cover_open: false,
    error: false,
    unplugged: false,
    secure_printing: true,
    serial: String::new(),
};

/// A free port nobody listens on.
fn closed_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// A mock with these ports open, and the POS side pointed at it.
async fn printer(control: Control, open: &[Port]) -> (Arc<Printer>, TcpPrinter) {
    let printer = Printer::new(control, None);
    let mut ports = Ports {
        raw: closed_port(),
        tls: closed_port(),
        epos: closed_port(),
    };
    for port in open {
        let addr = bind_port("127.0.0.1:0".parse().unwrap(), Arc::clone(&printer), *port)
            .await
            .unwrap();
        match port {
            Port::Raw => ports.raw = addr.port(),
            Port::Tls => ports.tls = addr.port(),
            Port::Epos => ports.epos = addr.port(),
        }
    }
    let pos = TcpPrinter::new(&format!("127.0.0.1:{}", ports.raw)).with_ports(ports);
    (printer, pos)
}

/// The jobs, once there are `n`: a raw one is recorded when its connection
/// closes.
async fn jobs(printer: &Printer, n: usize) -> Vec<Job> {
    for _ in 0..80 {
        if printer.jobs().len() >= n {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    printer.jobs()
}

#[tokio::test]
async fn secure_printing_swallows_a_job_in_clear() {
    let (printer, _) = printer(SECURE, &[]).await;
    let addr = bind_port(
        "127.0.0.1:0".parse().unwrap(),
        Arc::clone(&printer),
        Port::Raw,
    )
    .await
    .unwrap();
    // What the POS did before: no error, and no paper.
    let status = TcpPrinter::new(&format!("tcp://{addr}"))
        .send(RECEIPT)
        .await
        .unwrap();
    assert!(!status.status_known);
    assert!(!jobs(&printer, 1).await[0].printed);
}

#[tokio::test]
async fn each_printer_gets_the_best_way_in_it_has() {
    let cases: [(Control, &[Port], Port); 5] = [
        (SECURE, &[Port::Raw, Port::Tls, Port::Epos], Port::Tls),
        (SECURE, &[Port::Raw, Port::Epos], Port::Epos),
        // Secure Printing off: still encrypted.
        (Control::default(), &[Port::Raw, Port::Tls], Port::Tls),
        (Control::default(), &[Port::Raw, Port::Epos], Port::Epos),
        // An older Epson, a Sunmi.
        (Control::default(), &[Port::Raw], Port::Raw),
    ];
    for (control, open, expected) in cases {
        let (printer, pos) = printer(control, open).await;
        assert!(pos.ping().await, "{open:?}");
        for sent in 1..=2 {
            let status = pos.send(RECEIPT).await.unwrap();
            assert!(
                status.ready() && status.status_known,
                "{open:?}: {status:?}"
            );
            let jobs = jobs(&printer, sent).await;
            assert_eq!(jobs.len(), sent, "{open:?}: printed once");
            let job = &jobs[sent - 1];
            assert_eq!((job.port, job.printed), (expected, true), "{open:?}");
            assert_eq!(job.bytes, RECEIPT.len(), "{open:?}");
            assert!(job.text.contains("Total 12,00"), "{open:?}");
        }
        assert!(pos.ping().await, "{open:?}");
    }
}

#[tokio::test]
async fn the_drawer_opens_by_each_encrypted_way() {
    for port in [Port::Tls, Port::Epos] {
        let (printer, pos) = printer(SECURE, &[Port::Raw, port]).await;
        pos.send(&pos_print::drawer::kick_drawer_bytes())
            .await
            .unwrap();
        assert!(jobs(&printer, 1).await[0].drawer_kick, "{port:?}");
    }
}

/// Raw keeps the job of a stopped printer in its buffer, so it is accepted;
/// ePOS-Print drops it, so it is an error and the ticket can go again.
#[tokio::test]
async fn a_stopped_printer_is_reported_by_each_encrypted_way() {
    let stopped = [
        (
            Control {
                cover_open: true,
                ..SECURE
            },
            "cover_open",
            "EPTR_COVER_OPEN",
        ),
        (
            Control {
                paper: Paper::End,
                ..SECURE
            },
            "paper_end",
            "EPTR_REC_EMPTY",
        ),
        (
            Control {
                error: true,
                ..SECURE
            },
            "error",
            "EPTR_MECHANICAL",
        ),
    ];
    for (control, warning, code) in stopped {
        let (_, pos) = printer(control.clone(), &[Port::Tls]).await;
        let status = pos.send(RECEIPT).await.unwrap();
        assert!(!status.ready());
        assert_eq!(status.warnings, [warning]);

        let (printer, pos) = printer(control, &[Port::Epos]).await;
        // The status alone, as the owner alerts ask for it.
        assert_eq!(pos.send(&[]).await.unwrap().warnings, [warning]);
        assert!(printer.jobs().is_empty());
        match pos.send(RECEIPT).await {
            Err(TransportError::Refused(why)) => assert_eq!(why, code),
            other => panic!("{warning}: {other:?}"),
        }
        printer.set_control(SECURE);
        assert!(pos.send(RECEIPT).await.unwrap().ready());
        let out: Vec<bool> = printer.jobs().iter().map(|j| j.printed).collect();
        assert_eq!(out, [false, true]);
    }
}

#[tokio::test]
async fn paper_near_its_end_still_prints() {
    for port in [Port::Tls, Port::Epos] {
        let near = Control {
            paper: Paper::NearEnd,
            ..SECURE
        };
        let (_, pos) = printer(near, &[port]).await;
        let status = pos.send(RECEIPT).await.unwrap();
        assert!(status.ready());
        assert_eq!(status.warnings, ["paper_near_end"], "{port:?}");
    }
}

/// The answer is lost after the job went out: not an error, which would
/// offer the original ticket a second time, but not "all fine" either.
#[tokio::test]
async fn a_lost_answer_is_neither_an_error_nor_a_success() {
    let (printer, pos) = printer(SECURE, &[Port::Epos]).await;
    assert!(pos.ping().await, "the way in is found");
    printer.lose_next_answer();
    let status = pos.send(RECEIPT).await.unwrap();
    assert!(!status.ready() && !status.status_known);
    assert_eq!(printer.jobs().len(), 1, "never sent twice");
}

#[tokio::test]
async fn an_unplugged_printer_is_an_error_and_comes_back() {
    let (printer, pos) = printer(SECURE, &[Port::Raw, Port::Tls, Port::Epos]).await;
    assert!(pos.ping().await);
    printer.set_control(Control {
        unplugged: true,
        ..SECURE
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!pos.ping().await);
    assert!(matches!(
        pos.send(RECEIPT).await,
        Err(TransportError::Connect(_))
    ));
    printer.set_control(SECURE);
    let mut status = Err(TransportError::NotConfigured);
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        status = pos.send(RECEIPT).await;
        if jobs(&printer, 1).await.iter().any(|j| j.printed) {
            break;
        }
    }
    assert!(status.unwrap().ready());
}
