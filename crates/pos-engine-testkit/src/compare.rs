//! Field-by-field comparison of a request pili-pos built with an
//! official fixture's request: the business content only (products and
//! their names, quantities, prices, VAT, totals, payments, cost-center
//! type, referenced ticket, ticket medium), not the installation's
//! identity. What each POS names itself (payment ids and names, cost
//! center ids) is checked against our own table by [`check_own_names`].

use serde_json::{Value, json};

/// The business content of a request, independent of the installation.
pub fn business_view(d: &Value) -> Value {
    let mut view = serde_json::Map::new();
    view.insert("ticketMedium".into(), d["ticketMedium"].clone());
    if let Some(t) = d.get("transaction") {
        view.insert("transaction".into(), transaction_view(t));
    }
    // A table transfer: each side's cost center type and transaction.
    if let Some(transfer) = d.get("transfer") {
        let side = |name: &str| -> Value {
            Value::Array(
                transfer[name]
                    .as_array()
                    .map_or(&[][..], Vec::as_slice)
                    .iter()
                    .map(|item| {
                        json!({
                            "costCenter.type": item["costCenter"]["type"],
                            "transaction": transaction_view(&item["transaction"]),
                        })
                    })
                    .collect(),
            )
        };
        view.insert(
            "transfer".into(),
            json!({ "from": side("from"), "to": side("to") }),
        );
    }
    if let Some(f) = d.get("financials").and_then(Value::as_array) {
        // The order of the payment lines carries no meaning (a split
        // sale may list cash first or last): compare them sorted.
        let mut lines: Vec<Value> = f
            .iter()
            .map(|p| {
                json!({
                    "type": p["type"],
                    "amount": p["amount"],
                    "amountType": p["amountType"],
                })
            })
            .collect();
        lines.sort_by_key(|l| (l["type"].to_string(), l["amountType"].to_string()));
        view.insert("financials".into(), Value::Array(lines));
    }
    if let Some(cc) = d.get("costCenter") {
        view.insert("costCenter.type".into(), cc["type"].clone());
    }
    if let Some(r) = d.get("fdmRef") {
        view.insert("fdmRef".into(), r.clone());
    }
    // An invoice (M150, UC4121, UC4122): the customer and the labels of the events it
    // references (the counters are the answers of the FDM that signed the sales).
    if let Some(vat) = d.get("customerVatNo") {
        view.insert("customerVatNo".into(), vat.clone());
    }
    if let Some(refs) = d.get("fdmRefs").and_then(Value::as_array) {
        let labels: Vec<Value> = refs.iter().map(|r| r["eventLabel"].clone()).collect();
        view.insert("fdmRefLabels".into(), Value::Array(labels));
    }
    if d.get("drawer").is_some() {
        view.insert("drawer".into(), json!(true));
    }
    Value::Object(view)
}

/// The business content of a `transaction` object.
fn transaction_view(t: &Value) -> Value {
    let lines: Vec<Value> = t["transactionLines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            let p = &l["mainProduct"];
            json!({
                "lineType": l["lineType"],
                "productId": p["productId"],
                "productName": name_view(&p["productName"]),
                "departmentName": name_view(&p["departmentName"]),
                "departmentId": p["departmentId"],
                "quantity": p["quantity"],
                "quantityType": p["quantityType"],
                "negQuantityReason": p.get("negQuantityReason").cloned().unwrap_or(Value::Null),
                "unitPrice": p["unitPrice"],
                "vats": p["vats"].as_array().unwrap().iter()
                    .map(|v| json!({
                        "label": v["label"],
                        "price": v["price"],
                        "priceChanges": price_changes_view(v),
                    }))
                    .collect::<Vec<_>>(),
                "lineTotal": l["lineTotal"],
            })
        })
        .collect();
    json!({ "transactionLines": lines, "transactionTotal": t["transactionTotal"] })
}

/// A name without its case: the fixtures write "Burger of the CHEF", "Chef"
/// and "chef" for one product.
fn name_view(name: &Value) -> Value {
    name.as_str()
        .map_or(Value::Null, |n| n.to_lowercase().into())
}

/// The payment methods and the cost center of a till sale carry this POS's
/// own identifiers: a payment `(type, id, name)` of the table, by hand, and
/// a cost center with its id and the order as its reference.
pub fn check_own_names(uc: &str, d: &Value) {
    let financials = d["financials"].as_array().map_or(&[][..], Vec::as_slice);
    for p in financials.iter().filter(|p| p["amountType"] == "PAYMENT") {
        let (id, name) = match p["type"].as_str().unwrap() {
            "CASH" => ("1", "Cash"),
            "CARD_DEBIT" => ("2", "Card"),
            "CHEQUE_MEAL" => ("3", "Meal voucher"),
            "VOUCHER_STORE" => ("8", "Gift voucher"),
            other => panic!("{uc}: a payment of type {other}"),
        };
        assert_eq!(
            (&p["id"], &p["name"], &p["inputMethod"]),
            (&json!(id), &json!(name), &json!("MANUAL")),
            "{uc}: the payment {p}"
        );
    }
    let center = &d["costCenter"];
    if center["type"] == "TABLE" {
        let id = center["id"].as_str().unwrap();
        assert!(
            id.strip_prefix('T')
                .is_some_and(|n| n.parse::<u16>().is_ok()),
            "{uc}: the table {id}"
        );
        let reference = center["reference"].as_str().unwrap();
        assert!(
            reference
                .strip_prefix('O')
                .is_some_and(|n| n.parse::<i64>().is_ok()),
            "{uc}: the reference {reference}"
        );
    }
}

/// The price changes of a VAT entry as `[{scope, type, amount}]`; the
/// id and the name are free text and only their presence is checked
/// (by the caller's `check_identification`-style tests), the
/// `groupingId` is the POS's own counter. Null when the entry has none.
fn price_changes_view(vat: &Value) -> Value {
    match vat.get("priceChanges").and_then(Value::as_array) {
        Some(changes) if !changes.is_empty() => Value::Array(
            changes
                .iter()
                .map(|c| json!({ "scope": c["scope"], "type": c["type"], "amount": c["amount"] }))
                .collect(),
        ),
        _ => Value::Null,
    }
}

pub fn diff(path: &str, ours: &Value, fixture: &Value, out: &mut Vec<(String, Value, Value)>) {
    match (ours, fixture) {
        (Value::Object(a), Value::Object(b)) => {
            let mut keys: Vec<&String> = a.keys().chain(b.keys()).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                let child = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                diff(
                    &child,
                    a.get(k).unwrap_or(&Value::Null),
                    b.get(k).unwrap_or(&Value::Null),
                    out,
                );
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                diff(&format!("{path}[{i}]"), x, y, out);
            }
        }
        (Value::Number(a), Value::Number(b)) => {
            if (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() > 0.005 {
                out.push((path.to_string(), ours.clone(), fixture.clone()));
            }
        }
        _ if ours != fixture => out.push((path.to_string(), ours.clone(), fixture.clone())),
        _ => {}
    }
}
