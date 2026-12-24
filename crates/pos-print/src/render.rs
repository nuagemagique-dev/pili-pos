//! ESC/POS → plain-text renderer.
//!
//! Interprets the byte stream produced by [`crate::escpos::EscPosBuilder`]
//! and renders it as the text a thermal printer would lay down, one
//! line per printed line, honouring alignment and character size.
//!
//! Purpose: the certification dossier (§VI, `TICKETS_EXEMPLES_FR.md`)
//! must contain transcriptions of every ticket type. Hand-written
//! transcriptions drift from the implementation; rendering the real
//! `format_receipt` output guarantees the dossier matches what the
//! printer produces at the intake appointment.
//!
//! Only the commands the builder emits are interpreted; anything
//! unknown is skipped defensively.

use crate::escpos::PaperWidth;
use std::fmt::Write as _;

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
    Right,
}

/// Printed text with every run of whitespace, line breaks included,
/// as one space: a mention wrapped over two lines reads as one (the
/// 49-character "CECI N'EST PAS UN TICKET DE CAISSE T.V.A. VALABLE"
/// does not fit the 48 columns).
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Render an ESC/POS byte stream laid out for 80 mm paper to plain
/// text.
pub fn render_plain_text(bytes: &[u8]) -> String {
    render_plain_text_for(bytes, PaperWidth::Mm80)
}

/// Render an ESC/POS byte stream laid out for `paper` to plain text,
/// centring and right-aligning within that paper's columns.
pub fn render_plain_text_for(bytes: &[u8], paper: PaperWidth) -> String {
    let width = usize::from(crate::escpos::chars_per_line(paper));
    let mut out = String::new();
    let mut line = String::new();
    let mut align = Align::Left;
    let mut double_width = false;
    let mut utf8 = false;

    let flush = |line: &mut String, out: &mut String, align: Align, double_width: bool| {
        // A double-width glyph occupies two columns.
        let effective_width = if double_width { width / 2 } else { width };
        let content = line.trim_end();
        let padded = match align {
            Align::Left => content.to_string(),
            Align::Center => {
                let pad = effective_width.saturating_sub(columns(content)) / 2;
                format!("{}{}", " ".repeat(pad), content)
            }
            Align::Right => {
                let pad = effective_width.saturating_sub(columns(content));
                format!("{}{}", " ".repeat(pad), content)
            }
        };
        out.push_str(padded.trim_end());
        out.push('\n');
        line.clear();
    };

    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            0x0A => {
                flush(&mut line, &mut out, align, double_width);
                i += 1;
            }
            0x1B => {
                // ESC commands
                match bytes.get(i + 1) {
                    Some(b'a') => {
                        align = match bytes.get(i + 2) {
                            Some(1) => Align::Center,
                            Some(2) => Align::Right,
                            _ => Align::Left,
                        };
                        i += 3;
                    }
                    Some(b'E' | b'-' | b'M' | b't') => i += 3, // style/code page
                    Some(b'd') => {
                        // feed n lines
                        let n = bytes.get(i + 2).copied().unwrap_or(0);
                        for _ in 0..n {
                            out.push('\n');
                        }
                        i += 3;
                    }
                    Some(b'p') => i += 5, // drawer kick
                    // ESC @ (init) and every command this renderer does not draw.
                    other => {
                        utf8 &= other != Some(&b'@');
                        i += 2;
                    }
                }
            }
            // FS .: the double-byte mode off.
            0x1C if bytes.get(i + 1) == Some(&b'.') => i += 2,
            0x1C if bytes.get(i + 1..i + 3) == Some(b"(C") => {
                i = character_encoding(bytes, i, &mut utf8);
            }
            b if utf8 && !b.is_ascii() => {
                i = render_utf8(bytes, i, b, &mut line);
            }
            0x1D => {
                // GS commands
                match bytes.get(i + 1) {
                    Some(b'!') => {
                        let n = bytes.get(i + 2).copied().unwrap_or(0);
                        double_width = (n >> 4) & 0x0F > 0;
                        i += 3;
                    }
                    Some(b'V') => {
                        let _ = writeln!(out, "✂{}", "-".repeat(width - 1));
                        i += 4;
                    }
                    Some(b'(') if bytes.get(i + 2) == Some(&b'k') => {
                        i = render_qr(bytes, i, width, &mut out);
                    }
                    // GS h n / GS w n / GS H n / GS f n: barcode settings, one parameter.
                    Some(b'h' | b'w' | b'H' | b'f') => i += 3,
                    Some(b'k') => i = render_barcode(bytes, i, width, &mut out),
                    Some(b'v') => i = render_image(bytes, i, width, &mut out),
                    _ => i += 2,
                }
            }
            b => {
                line.push(crate::escpos::decode_cp858(b));
                i += 1;
            }
        }
    }
    if !line.is_empty() {
        flush(&mut line, &mut out, align, double_width);
    }
    out
}

/// Read the `FS ( C pL pH fn ...` at `at`: function 48 selects UTF-8 (m = 2
/// or 50) or not. Returns where the next command starts.
fn character_encoding(bytes: &[u8], at: usize, utf8: &mut bool) -> usize {
    let byte = |n: usize| bytes.get(at + n).copied().unwrap_or(0);
    if byte(5) == 48 {
        *utf8 = matches!(byte(6), 2 | 50);
    }
    at + 5 + usize::from(byte(3)) + (usize::from(byte(4)) << 8)
}

/// Add the UTF-8 character that starts at `at` with `first` to `line`;
/// returns where the next one starts.
fn render_utf8(bytes: &[u8], at: usize, first: u8, line: &mut String) -> usize {
    let len = match first {
        0xF0.. => 4,
        0xE0.. => 3,
        _ => 2,
    };
    let end = (at + len).min(bytes.len());
    line.push_str(&String::from_utf8_lossy(&bytes[at..end]));
    end
}

/// Draw the placeholder of the QR function `GS ( k pL pH cn fn ...` at `at`
/// when it is the one that stores the data (180); returns where the next
/// command starts.
fn render_qr(bytes: &[u8], at: usize, width: usize, out: &mut String) -> usize {
    let byte = |n: usize| bytes.get(at + n).copied().unwrap_or(0);
    let next = at + 5 + (usize::from(byte(3)) | (usize::from(byte(4)) << 8));
    if byte(6) == 80 {
        // The payload comes after cn/fn/m.
        let data = bytes.get(at + 8..next.min(bytes.len())).unwrap_or_default();
        let data = String::from_utf8_lossy(data);
        let _ = writeln!(out, "{:^width$}", format!("[QR: {data}]"));
    }
    next
}

/// Draw the placeholder of the raster image (`GS v 0`) at `at`; returns
/// where the next command starts.
fn render_image(bytes: &[u8], at: usize, width: usize, out: &mut String) -> usize {
    let byte = |n: usize| usize::from(bytes.get(at + n).copied().unwrap_or(0));
    let bytes_per_row = byte(4) | (byte(5) << 8);
    let rows = byte(6) | (byte(7) << 8);
    let _ = writeln!(out, "{:^width$}", "[IMAGE]");
    at + 8 + bytes_per_row * rows
}

/// The columns `text` takes, two per Chinese character.
fn columns(text: &str) -> usize {
    text.chars()
        .map(|ch| if crate::escpos::is_wide(ch) { 2 } else { 1 })
        .sum()
}

/// Draw the barcode placeholder of the `GS k m n d1...dn` (function B,
/// m = 65 to 73) that starts at `at`; returns where the next command starts.
fn render_barcode(bytes: &[u8], at: usize, width: usize, out: &mut String) -> usize {
    let m = bytes.get(at + 2).copied().unwrap_or(0);
    if !(65..=73).contains(&m) {
        return at + 2;
    }
    let n = usize::from(bytes.get(at + 3).copied().unwrap_or(0));
    let end = (at + 4 + n).min(bytes.len());
    let data = bytes.get(at + 4..end).unwrap_or_default();
    let _ = writeln!(
        out,
        "{:^width$}",
        format!("[BARCODE: {}]", barcode_text(m, data))
    );
    at + 4 + n
}

/// What a barcode of GS k type `m` encodes, as text: the CODE128 code set
/// selectors (`{A`, `{B`, `{C`) are dropped, set C pairs are digit pairs.
fn barcode_text(m: u8, data: &[u8]) -> String {
    if m != 73 {
        return String::from_utf8_lossy(data).into_owned();
    }
    let mut out = String::new();
    let mut code_c = false;
    let mut i = 0;
    while i < data.len() {
        if data[i] == b'{' && matches!(data.get(i + 1), Some(b'A' | b'B' | b'C')) {
            code_c = data[i + 1] == b'C';
            i += 2;
        } else if code_c {
            let _ = write!(out, "{:02}", data[i]);
            i += 1;
        } else {
            out.push(char::from(data[i]));
            i += 1;
        }
    }
    out
}

/// Test helper: `print` laid out for 58 mm fits 35 columns and prints
/// every character of its 80 mm layout in the same order (nothing
/// truncated, only rewrapped). Spaces, rules and the QR placeholder's
/// width are not compared (nor the barcode placeholder's): the renderer
/// writes the placeholder, the printer draws the code.
#[cfg(test)]
pub(crate) fn assert_58_mm_prints_the_80_mm_words(print: impl Fn(PaperWidth) -> Vec<u8>) {
    let words = |paper| {
        let text = render_plain_text_for(&print(paper), paper);
        for line in text.lines().filter(|l| {
            !l.trim_start().starts_with("[QR: ") && !l.trim_start().starts_with("[BARCODE: ")
        }) {
            assert!(
                line.chars().count() <= usize::from(crate::escpos::chars_per_line(paper)),
                "{paper:?}: {} columns: {line:?}",
                line.chars().count()
            );
        }
        text.split_whitespace()
            .filter(|w| !w.chars().all(|c| matches!(c, '-' | '=' | '.' | '✂')))
            .collect::<String>()
    };
    assert_eq!(words(PaperWidth::Mm58), words(PaperWidth::Mm80));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::escpos::{Alignment, EscPosBuilder};

    #[test]
    fn renders_aligned_text() {
        let mut p = EscPosBuilder::new();
        p.align(Alignment::Center);
        p.textln("HELLO");
        p.align(Alignment::Left);
        p.text_columns("TOTAL", "12.00");
        let text = render_plain_text(&p.build());
        let lines: Vec<&str> = text.lines().collect();
        // centered within 48 chars: (48-5)/2 = 21 spaces
        assert_eq!(lines[0], format!("{}HELLO", " ".repeat(21)));
        assert!(lines[1].starts_with("TOTAL"));
        assert!(lines[1].ends_with("12.00"));
        assert_eq!(lines[1].len(), 48);
    }

    #[test]
    fn renders_within_the_58_mm_columns() {
        let mut p = EscPosBuilder::for_paper(PaperWidth::Mm58);
        p.align(Alignment::Right);
        p.textln("END");
        p.align(Alignment::Left);
        p.cut();
        let text = render_plain_text_for(&p.build(), PaperWidth::Mm58);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], format!("{}END", " ".repeat(32)));
        assert_eq!(lines[1].chars().count(), 35);
    }

    #[test]
    fn renders_qr_placeholder_with_data() {
        let mut p = EscPosBuilder::new();
        p.qr_code("https://www.gs2.be/abc", 6);
        let text = render_plain_text(&p.build());
        assert!(text.contains("[QR: https://www.gs2.be/abc]"));
    }

    #[test]
    fn renders_a_code128_barcode_placeholder_and_swallows_its_settings() {
        let mut p = EscPosBuilder::new();
        p.align(Alignment::Center);
        p.barcode_code128_digits("123456789012");
        p.lf();
        p.textln("after");
        let text = render_plain_text(&p.build());
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0].trim(), "[BARCODE: 123456789012]");
        // The parameter bytes of GS h, GS w and GS H never print as text.
        assert!(!text.contains('P') && !text.contains('\u{2}'), "{text:?}");
        assert!(text.lines().any(|l| l.trim() == "after"), "{text:?}");
    }

    #[test]
    fn a_code_set_c_barcode_renders_its_digit_pairs() {
        assert_eq!(barcode_text(73, &[b'{', b'C', 12, 34, 56]), "123456");
        assert_eq!(barcode_text(73, b"{B0042"), "0042");
    }

    #[test]
    fn cut_renders_scissor_line() {
        let mut p = EscPosBuilder::new();
        p.textln("x");
        p.cut();
        let text = render_plain_text(&p.build());
        assert!(text.contains('✂'));
    }

    #[test]
    fn renders_right_aligned_text() {
        let mut p = EscPosBuilder::new();
        p.align(Alignment::Right);
        p.textln("END");
        let text = render_plain_text(&p.build());
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], format!("{}END", " ".repeat(45)));
    }

    #[test]
    fn renders_raster_image_placeholder() {
        let mut p = EscPosBuilder::new();
        p.raster_image(16, 1, &[0u8, 0u8]);
        let text = render_plain_text(&p.build());
        assert!(text.contains("[IMAGE]"));
    }

    #[test]
    fn feed_lines_produce_blank_lines() {
        let mut p = EscPosBuilder::new();
        p.textln("before");
        p.feed(3);
        p.textln("after");
        let text = render_plain_text(&p.build());
        let lines: Vec<&str> = text.lines().collect();
        // "before", then 3 blank feed lines, then "after".
        assert_eq!(lines[0], "before");
        assert_eq!(lines[1], "");
        assert_eq!(lines[2], "");
        assert_eq!(lines[3], "");
        assert_eq!(lines[4], "after");
    }

    #[test]
    fn accented_characters_decode_correctly_in_rendered_text() {
        let mut p = EscPosBuilder::new();
        p.textln("Crème brûlée à la carte");
        let text = render_plain_text(&p.build());
        assert!(text.contains("Crème brûlée à la carte"));
    }
}
