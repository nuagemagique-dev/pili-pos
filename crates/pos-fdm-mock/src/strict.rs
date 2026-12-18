//! The rules a real FDM checks on a sign input beyond the GraphQL types
//! (POS description v2.2, 2.2.2; FDM description v1.4, 2.2), mirrored
//! from the Pili FDM (`fdm-service/src/validate.rs`): the header
//! (modulo 97 of vatNo, estNo and employeeId, a 14-character posId, a
//! GUID bookingPeriodId, posSwVersion of at most 36 characters, the
//! ticket number range), text without white space at either end and of
//! 1 to 600 characters, a groupingId above 0, and the totals
//! (`lineTotal` is the sum of its vat prices and their price changes,
//! `transactionTotal` the sum of the lines).
//!
//! On by default; `MOCK_FDM_LENIENT=1` or `{"lenient": true}` on
//! `/mock/control` turns it off for a test that sends bad data on
//! purpose.

use serde_json::{Map, Value};

/// The highest counter or ticket number (POS description v2.2, 2.2.2).
const MAX_NUMBER: i64 = 999_999_999;

/// The longest free text (POS description v2.2, 2.2.2).
const MAX_TEXT: usize = 600;

/// Keys of a free text (1 to 600 characters) wherever they appear.
const FREE_TEXT_KEYS: [&str; 10] = [
    "productId",
    "productName",
    "departmentId",
    "departmentName",
    "name",
    "id",
    "reference",
    "provider",
    "terminalId",
    "deviceId",
];

/// The first rule `data` breaks, as the refusal's message.
pub(crate) fn problem(data: &Value) -> Option<String> {
    header(data).err().or_else(|| walk(data, "data").err())
}

fn digits(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn mod97(body: u64, check: u64) -> bool {
    97 - body % 97 == check
}

pub(crate) fn vat_no_ok(vat_no: &str) -> bool {
    let Some(rest) = vat_no.strip_prefix("BE") else {
        return false;
    };
    rest.len() == 10
        && rest.starts_with(['0', '1'])
        && digits(rest).is_some()
        && mod97(
            digits(&rest[..8]).unwrap_or(0),
            digits(&rest[8..]).unwrap_or(0),
        )
}

pub(crate) fn est_no_ok(est_no: &str) -> bool {
    est_no.len() == 10
        && digits(est_no).is_some()
        && est_no.starts_with(['2', '3', '4', '5', '6', '7', '8'])
        && mod97(
            digits(&est_no[..8]).unwrap_or(0),
            digits(&est_no[8..]).unwrap_or(0),
        )
}

pub(crate) fn employee_id_ok(id: &str) -> bool {
    if id.len() != 11 || digits(id).is_none() {
        return false;
    }
    let body = digits(&id[..9]).unwrap_or(0);
    let check = digits(&id[9..]).unwrap_or(0);
    // Born from 2000 on: 2 before the nine digits.
    mod97(body, check) || mod97(2_000_000_000 + body, check)
}

fn guid_ok(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => *b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(b),
        })
}

fn header(data: &Value) -> Result<(), String> {
    let text = |key: &str| data.get(key).and_then(Value::as_str);
    if let Some(vat_no) = text("vatNo")
        && !vat_no_ok(vat_no)
    {
        return Err(format!(
            "data.vatNo: BE and ten digits that pass modulo 97 are expected ({vat_no:?})."
        ));
    }
    if let Some(est_no) = text("estNo")
        && !est_no_ok(est_no)
    {
        return Err(format!(
            "data.estNo: ten digits that pass modulo 97 are expected ({est_no:?})."
        ));
    }
    if let Some(pos_id) = text("posId")
        && !(pos_id.len() == 14
            && pos_id
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
    {
        return Err("data.posId: 14 upper-case letters and digits are expected.".into());
    }
    if let Some(no) = data.get("posFiscalTicketNo").and_then(Value::as_i64)
        && !(1..=MAX_NUMBER).contains(&no)
    {
        return Err(format!(
            "data.posFiscalTicketNo: a value from 1 to {MAX_NUMBER} is expected."
        ));
    }
    if let Some(version) = text("posSwVersion")
        && !(1..=36).contains(&version.chars().count())
    {
        return Err("data.posSwVersion: 1 to 36 characters are expected.".into());
    }
    if let Some(id) = text("bookingPeriodId")
        && !guid_ok(id)
    {
        return Err(
            "data.bookingPeriodId: a GUID with dashes and lower-case letters is expected.".into(),
        );
    }
    if let Some(date) = text("bookingDate")
        && chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err()
    {
        return Err("data.bookingDate: an RFC 3339 full-date (YYYY-MM-DD) is expected.".into());
    }
    if let Some(id) = text("employeeId")
        && !employee_id_ok(id)
    {
        return Err(format!(
            "data.employeeId: eleven digits that pass modulo 97 are expected ({id:?})."
        ));
    }
    Ok(())
}

fn walk(value: &Value, path: &str) -> Result<(), String> {
    match value {
        Value::Object(map) => {
            for (key, item) in map {
                let here = format!("{path}.{key}");
                if let Some(text) = item.as_str() {
                    if text.trim() != text {
                        return Err(format!(
                            "{here}: a text may not start or end with white space."
                        ));
                    }
                    if FREE_TEXT_KEYS.contains(&key.as_str())
                        && !(1..=MAX_TEXT).contains(&text.chars().count())
                    {
                        return Err(format!("{here}: 1 to {MAX_TEXT} characters are expected."));
                    }
                }
                if key == "groupingId" && item.as_i64().is_some_and(|g| g <= 0) {
                    return Err(format!("{here}: a value above 0 is expected."));
                }
                walk(item, &here)?;
            }
            if map.contains_key("transactionLines") {
                transaction(map, path)?;
            }
            Ok(())
        }
        Value::Array(items) => items
            .iter()
            .enumerate()
            .try_for_each(|(i, item)| walk(item, &format!("{path}[{i}]"))),
        _ => Ok(()),
    }
}

/// An amount in cents (the multiple of 0.01 is checked elsewhere).
#[expect(
    clippy::cast_possible_truncation,
    clippy::as_conversions,
    reason = "amounts of a test FDM, far below i64"
)]
pub(crate) fn cents(value: Option<&Value>) -> i64 {
    (value.and_then(Value::as_f64).unwrap_or(0.0) * 100.0).round() as i64
}

/// The products whose vat objects make the line: the main product and
/// its sub-products (a composite's main product has none).
pub(crate) fn line_products(line: &Value) -> impl Iterator<Item = &Value> {
    line.get("mainProduct").into_iter().chain(
        line.get("subProducts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten(),
    )
}

/// The vat objects of a line with, each, its price plus its price
/// changes in cents.
pub(crate) fn line_vats(line: &Value) -> impl Iterator<Item = (&str, i64)> {
    line_products(line)
        .filter_map(|p| p.get("vats").and_then(Value::as_array))
        .flatten()
        .map(|vat| {
            let changes: i64 = vat
                .get("priceChanges")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|c| cents(c.get("amount")))
                .sum();
            (
                vat.get("label").and_then(Value::as_str).unwrap_or("B"),
                cents(vat.get("price")) + changes,
            )
        })
}

fn transaction(map: &Map<String, Value>, path: &str) -> Result<(), String> {
    let mut sum = 0;
    for (i, line) in map
        .get("transactionLines")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let line_sum: i64 = line_vats(line).map(|(_, c)| c).sum();
        if cents(line.get("lineTotal")) != line_sum {
            return Err(format!(
                "{path}.transactionLines[{i}].lineTotal must be the sum of the vat prices and of their price changes."
            ));
        }
        sum += line_sum;
    }
    if map.contains_key("transactionTotal") && cents(map.get("transactionTotal")) != sum {
        return Err(format!(
            "{path}.transactionTotal must be the sum of the lineTotal of every line."
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sale() -> Value {
        json!({
            "vatNo": "BE0000000097",
            "estNo": "2000000042",
            "posId": "CPOS0031234567",
            "posFiscalTicketNo": 1,
            "posSwVersion": "pili-pos/1.0.0",
            "terminalId": "POS-1",
            "deviceId": "DEV1",
            "bookingPeriodId": "8f1c2c1e-0000-4000-8000-000000000001",
            "bookingDate": "2026-09-27",
            "employeeId": "75061189702",
            "transaction": {
                "transactionLines": [{
                    "lineType": "SINGLE_PRODUCT",
                    "mainProduct": {
                        "productId": "1", "productName": "Maki",
                        "departmentId": "1", "departmentName": "Food",
                        "vats": [{ "label": "B", "price": 10.0, "priceChanges": [
                            { "groupingId": 1, "id": "D", "name": "Promo", "amount": -1.5 }
                        ] }]
                    },
                    "lineTotal": 8.5
                }],
                "transactionTotal": 8.5
            }
        })
    }

    #[test]
    fn a_valid_sale_passes() {
        assert_eq!(problem(&sale()), None);
        // The robot user and an employee born after 2000.
        assert!(employee_id_ok("00000000029"));
        assert!(employee_id_ok("75061189731"));
    }

    #[test]
    fn each_broken_rule_is_refused() {
        for (pointer, value, field) in [
            ("/vatNo", json!("BE0000000098"), "vatNo"),
            ("/estNo", json!("1000000042"), "estNo"),
            ("/posId", json!("cpos0031234567"), "posId"),
            ("/posFiscalTicketNo", json!(0), "posFiscalTicketNo"),
            ("/posSwVersion", json!("x".repeat(37)), "posSwVersion"),
            (
                "/bookingPeriodId",
                json!("8F1C2C1E-0000-4000-8000-000000000001"),
                "bookingPeriodId",
            ),
            ("/employeeId", json!("75061189703"), "employeeId"),
            ("/terminalId", json!("POS-1 "), "terminalId"),
            (
                "/transaction/transactionLines/0/mainProduct/productName",
                json!(""),
                "productName",
            ),
            (
                "/transaction/transactionLines/0/mainProduct/productName",
                json!("a".repeat(601)),
                "productName",
            ),
            (
                "/transaction/transactionLines/0/mainProduct/vats/0/priceChanges/0/groupingId",
                json!(0),
                "groupingId",
            ),
            (
                "/transaction/transactionLines/0/lineTotal",
                json!(10.0),
                "lineTotal",
            ),
            (
                "/transaction/transactionTotal",
                json!(10.0),
                "transactionTotal",
            ),
        ] {
            let mut data = sale();
            *data.pointer_mut(pointer).unwrap() = value;
            let message = problem(&data).unwrap_or_else(|| panic!("{pointer} passed"));
            assert!(message.contains(field), "{pointer}: {message}");
        }
    }
}
