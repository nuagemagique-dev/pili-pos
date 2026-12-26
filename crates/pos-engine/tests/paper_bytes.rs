//! What reaches the printer, byte for byte: every paper of the till is read
//! back with a strict ESC/POS reader, written from Epson's command list and
//! not from our own builder. An unknown command, a parameter out of its range,
//! a stray control byte, a missing or second cut, or a QR code that is not the
//! signed URL fails here. The real printer still has to show that it is
//! legible (`docs/android/REAL_DEVICE_CHECKS.md`).

use std::collections::BTreeSet;
use std::time::Duration;

use pos_core::user::UserRole;
use pos_engine_testkit::TestApp;
use pos_engine_testkit::acts::{ACTS, OPERATOR, act, prepare};
use pos_engine_testkit::devices::PrinterSink;
use pos_print::escpos::PaperWidth;
use serde_json::Value;

/// What a job makes the printer do.
#[derive(Debug, Default)]
struct Read {
    text: usize,
    cuts: usize,
    kicks: usize,
    qr_codes: Vec<String>,
}

/// The QR code settings since the last `ESC @`.
#[derive(Debug, Default)]
struct Qr {
    model_2: bool,
    module: u8,
    level_m: bool,
    data: Option<String>,
}

impl Qr {
    /// One `GS ( k` function: the data when it prints the code.
    fn function(&mut self, body: &[u8]) -> Result<Option<String>, &'static str> {
        match body {
            [49, 65, 50, 0] => self.model_2 = true,
            [49, 67, n] => self.module = *n,
            [49, 69, n] => self.level_m = *n == 49,
            [49, 80, 48, data @ ..] => {
                self.data = Some(String::from_utf8(data.to_vec()).map_err(|_| "QR data")?);
            }
            [49, 81, 48] => {
                if !(self.model_2 && self.level_m && (3..=16).contains(&self.module)) {
                    return Err("a QR code that is not model 2, level M, 3 to 16 dots");
                }
                return self.data.clone().map(Some).ok_or("a QR code without data");
            }
            _ => return Err("unknown QR function"),
        }
        Ok(None)
    }
}

/// Read one job. Panics, saying where, on anything the command list does not
/// have.
fn read(job: &[u8]) -> Read {
    let mut done = Read::default();
    let mut qr = Qr::default();
    let mut started = false;
    let mut at = 0;
    let byte = |i: usize| -> u8 {
        *job.get(i)
            .unwrap_or_else(|| panic!("the job stops inside a command, at {i}"))
    };
    while at < job.len() {
        let wrong = |what: &str| -> ! {
            let end = (at + 8).min(job.len());
            panic!("{what} at {at}: {:02X?}", &job[at..end])
        };
        let within = |n: u8, range: std::ops::RangeInclusive<u8>| {
            if !range.contains(&n) {
                wrong("parameter out of range");
            }
        };
        let status_query = byte(at) == 0x10;
        let kick = byte(at) == 0x1B && byte(at + 1) == b'p';
        let init = byte(at) == 0x1B && byte(at + 1) == b'@';
        if !(status_query || kick || init) {
            if !started {
                wrong("printed before ESC @");
            }
            if done.cuts > 0 {
                wrong("printed after the cut");
            }
        }
        at += match byte(at) {
            b'\n' => 1,
            // DLE EOT n
            0x10 => {
                if byte(at + 1) != 0x04 {
                    wrong("unknown DLE command");
                }
                within(byte(at + 2), 1..=4);
                3
            }
            0x1B => match byte(at + 1) {
                b'@' => {
                    started = true;
                    qr = Qr::default();
                    2
                }
                // The code page of the euro sign, CP858.
                b't' => {
                    within(byte(at + 2), 19..=19);
                    3
                }
                b'a' | b'-' => {
                    within(byte(at + 2), 0..=2);
                    3
                }
                b'E' | b'M' => {
                    within(byte(at + 2), 0..=1);
                    3
                }
                b'd' => 3,
                b'p' => {
                    within(byte(at + 2), 0..=1);
                    assert!(byte(at + 3) < byte(at + 4), "the pulse is on, then off");
                    done.kicks += 1;
                    5
                }
                _ => wrong("unknown ESC command"),
            },
            0x1D => match byte(at + 1) {
                b'!' => {
                    within(byte(at + 2) & 0x0F, 0..=7);
                    within(byte(at + 2) >> 4, 0..=7);
                    3
                }
                b'V' => {
                    within(byte(at + 2), 65..=66);
                    done.cuts += 1;
                    4
                }
                b'(' if byte(at + 2) == b'k' => {
                    let length = usize::from(byte(at + 3)) + 256 * usize::from(byte(at + 4));
                    let end = at + 5 + length;
                    byte(end - 1);
                    match qr.function(&job[at + 5..end]) {
                        Ok(printed) => done.qr_codes.extend(printed),
                        Err(what) => wrong(what),
                    }
                    5 + length
                }
                _ => wrong("unknown GS command"),
            },
            0..=0x1F | 0x7F => wrong("a control byte in the text"),
            _ => {
                done.text += 1;
                1
            }
        };
    }
    done
}

/// The jobs, once no new one came for a while.
async fn settled(printer: &PrinterSink) -> Vec<Vec<u8>> {
    let mut seen = 0;
    loop {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let jobs = printer.raw_jobs();
        if jobs.len() == seen {
            return jobs;
        }
        seen = jobs.len();
    }
}

#[tokio::test]
async fn every_paper_is_made_of_known_commands_and_cut_once() {
    for paper in [PaperWidth::Mm80, PaperWidth::Mm58] {
        for (name, _) in ACTS {
            let app = TestApp::new().await;
            app.use_admission_mock().await;
            app.login_as(OPERATOR, UserRole::Admin);
            app.enable_peppol_section();
            let printer = PrinterSink::start().await;
            app.set_printer(&printer.addr);
            app.state.config.lock().unwrap().printer_paper_mm = paper;
            let ready = prepare(&app, name).await;
            act(&app, &ready).await.unwrap();

            let mut on_paper = BTreeSet::new();
            for job in settled(&printer).await {
                let done = read(&job);
                if done.text > 0 {
                    assert_eq!(done.cuts, 1, "{name} on {paper:?}: one cut");
                } else {
                    assert_eq!(done.cuts, 0, "{name} on {paper:?}: a blank paper");
                }
                assert!(done.kicks <= 1, "{name}: the drawer opens once");
                assert!(done.qr_codes.len() <= 1, "{name}: one QR code");
                on_paper.extend(done.qr_codes);
            }
            // Each sale's own URL, and nothing else, is in the QR codes.
            let signed: BTreeSet<String> = app
                .fiscal_events()
                .iter()
                .filter(|e| e.event_type == "N")
                .map(|e| {
                    let answer: Value =
                        serde_json::from_str(e.fdm_response_json.as_deref().unwrap()).unwrap();
                    answer["verificationUrl"].as_str().unwrap().to_string()
                })
                .collect();
            assert_eq!(on_paper, signed, "{name} on {paper:?}");
        }
    }
}

/// The reader itself refuses what a printer would not understand.
#[test]
fn the_reader_refuses_a_bad_job() {
    let good = b"\x1B@\x1Bt\x13Maki 12,00\n\x1DV\x42\x03";
    let done = read(good);
    assert_eq!((done.text, done.cuts), (10, 1));
    for bad in [
        &b"Maki\n"[..],
        b"\x1B@Maki\n\x1DV\x42\x03more\n",
        b"\x1B@Ma\x07ki\n\x1DV\x42\x03",
        b"\x1B@\x1Bz\x01",
        b"\x1B@\x1Ba\x09",
        b"\x1B@\x1D(k\x03\x00\x31\x51\x30",
        b"\x1B@Maki\n\x1DV",
    ] {
        assert!(
            std::panic::catch_unwind(|| read(bad)).is_err(),
            "{bad:02X?}"
        );
    }
}
