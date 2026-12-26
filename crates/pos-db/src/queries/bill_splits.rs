//! The split bill (migration 109): one order per person's bill, taken from
//! the units of a table's order. See `schema_split.rs` for the rules.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, params};

use super::orders::{insert_entry, recalculate_order_totals};
use super::with_savepoint;

/// Units of one line of the table that go on a person's bill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitUnits {
    pub line_id: i64,
    pub quantity: i32,
}

/// Create the draft bill holding `units` of the lines of `parent`. The
/// caller checked them: lines of this order, whole quantities, every entry
/// already registered by a P, something left on the table. Returns the
/// draft's order id. The table's order does not change.
pub fn create_draft(conn: &Connection, parent: i64, units: &[SplitUnits]) -> rusqlite::Result<i64> {
    with_savepoint(conn, |conn| {
        conn.execute(
            "INSERT INTO orders (table_number, order_type, status, user_insz, created_at,
                                 subtotal_cents, total_cents)
             SELECT table_number, order_type, 'open', user_insz,
                    strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), 0, 0
             FROM orders WHERE id = ?1",
            params![parent],
        )?;
        let child = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO bill_splits (child_order_id, parent_order_id) VALUES (?1, ?2)",
            params![child, parent],
        )?;
        let mut copies: BTreeMap<i64, i64> = BTreeMap::new();
        for unit in units {
            let line = copy_units(conn, child, unit)?;
            copies.insert(unit.line_id, line);
        }
        // The paid options of a weighed bowl stay with their bowl.
        for (option, bowl) in super::bowls::links_of_order(conn, parent)? {
            if let (Some(option), Some(bowl)) = (copies.get(&option), copies.get(&bowl)) {
                super::bowls::link_option(conn, *option, *bowl, child)?;
            }
        }
        recalculate_order_totals(conn, child)?;
        Ok(child)
    })
}

/// Copy `unit` onto the draft `child`: the line, its entry (already
/// registered under the table, so nothing is sent or printed again) and its
/// share of the line's discounts.
fn copy_units(conn: &Connection, child: i64, unit: &SplitUnits) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO order_lines (id, order_id, menu_item_id, quantity, unit_price_cents, vat_code,
                                  name, modifiers_json, created_at, department_id,
                                  department_name, weight_grams, weighed_amount_cents)
         SELECT 1 + MAX((SELECT MAX(id) FROM order_lines),
                        COALESCE((SELECT MAX(line_id) FROM order_entries), 0)),
                ?1, menu_item_id, ?3, unit_price_cents, vat_code, name, modifiers_json,
                created_at, department_id, department_name, weight_grams, weighed_amount_cents
         FROM order_lines WHERE id = ?2",
        params![child, unit.line_id, unit.quantity],
    )?;
    let line = conn.last_insert_rowid();
    insert_entry(conn, line, unit.quantity, "entry")?;
    conn.execute(
        "UPDATE order_entries
         SET sent_event_id = (SELECT MAX(sent_event_id) FROM order_entries WHERE line_id = ?1)
         WHERE line_id = ?2",
        params![unit.line_id, line],
    )?;
    conn.execute(
        "INSERT INTO bill_split_lines (child_line_id, child_order_id, parent_line_id, quantity)
         VALUES (?1, ?2, ?3, ?4)",
        params![line, child, unit.line_id, unit.quantity],
    )?;
    #[cfg(feature = "hubrise")]
    share_changes(conn, unit, line)?;
    Ok(line)
}

/// The units' share of the line's discounts, cut to the cent: what is lost
/// in the cut stays on the table, so the last bill gets it.
#[cfg(feature = "hubrise")]
fn share_changes(conn: &Connection, unit: &SplitUnits, child_line: i64) -> rusqlite::Result<()> {
    use super::price_changes::{NewPriceChange, add_to_line, by_line};
    let (parent, whole): (i64, i64) = conn.query_row(
        "SELECT order_id, quantity FROM order_lines WHERE id = ?1",
        params![unit.line_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let changes = by_line(conn, parent)?
        .remove(&unit.line_id)
        .unwrap_or_default();
    let shares: Vec<_> = changes
        .iter()
        .map(|c| NewPriceChange {
            grouping_id: c.grouping_id,
            change_id: &c.change_id,
            name: &c.name,
            scope: &c.scope,
            change_type: &c.change_type,
            amount_cents: c.amount_cents * i64::from(unit.quantity) / whole,
        })
        .filter(|c| c.amount_cents != 0)
        .collect();
    add_to_line(conn, child_line, &shares)
}

/// The bill `child` is sold: its units leave the table's order, in the
/// archive transaction of the sale. Does nothing for any other order.
pub fn settle(conn: &Connection, child: i64) -> rusqlite::Result<()> {
    let parent: Option<i64> = conn
        .query_row(
            "SELECT parent_order_id FROM bill_splits
             WHERE child_order_id = ?1 AND settled_at IS NULL",
            params![child],
            |r| r.get(0),
        )
        .optional()?;
    let Some(parent) = parent else {
        return Ok(());
    };
    with_savepoint(conn, |conn| {
        for (child_line, unit) in lines_of(conn, child)? {
            take_from_entries(conn, child, &unit)?;
            #[cfg(feature = "hubrise")]
            take_changes(conn, child_line, &unit)?;
            #[cfg(not(feature = "hubrise"))]
            let _ = child_line;
            let left: i64 = conn.query_row(
                "SELECT quantity - ?2 FROM order_lines WHERE id = ?1",
                params![unit.line_id, unit.quantity],
                |r| r.get(0),
            )?;
            if left > 0 {
                conn.execute(
                    "UPDATE order_lines SET quantity = ?2 WHERE id = ?1",
                    params![unit.line_id, left],
                )?;
            } else {
                super::bowls::unlink(conn, unit.line_id)?;
                conn.execute(
                    "DELETE FROM order_lines WHERE id = ?1",
                    params![unit.line_id],
                )?;
            }
        }
        conn.execute(
            "UPDATE bill_splits SET settled_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE child_order_id = ?1",
            params![child],
        )?;
        // A provisional bill printed before no longer matches the table.
        conn.execute(
            "UPDATE orders SET pre_bill_at = NULL WHERE id = ?1",
            params![parent],
        )?;
        recalculate_order_totals(conn, parent)
    })
}

/// The lines of the bill, each with the units of the table it stands for.
fn lines_of(conn: &Connection, child: i64) -> rusqlite::Result<Vec<(i64, SplitUnits)>> {
    let mut stmt = conn.prepare(
        "SELECT child_line_id, parent_line_id, quantity FROM bill_split_lines
         WHERE child_order_id = ?1 ORDER BY child_line_id",
    )?;
    stmt.query_map(params![child], |r| {
        Ok((
            r.get(0)?,
            SplitUnits {
                line_id: r.get(1)?,
                quantity: r.get(2)?,
            },
        ))
    })?
    .collect()
}

/// Take the units off the line's additions, the latest first: a discounted
/// line carries its discount on its latest addition.
fn take_from_entries(conn: &Connection, child: i64, unit: &SplitUnits) -> rusqlite::Result<()> {
    let additions: Vec<(i64, i32)> = conn
        .prepare(
            "SELECT e.id, e.quantity - COALESCE((SELECT SUM(s.quantity) FROM bill_split_entries s
                                                 WHERE s.parent_entry_id = e.id), 0) AS free
             FROM order_entries e WHERE e.line_id = ?1 AND e.quantity > 0 ORDER BY e.id DESC",
        )?
        .query_map(params![unit.line_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut left = unit.quantity;
    for (entry, free) in additions {
        let taken = free.min(left);
        if taken > 0 {
            conn.execute(
                "INSERT INTO bill_split_entries (child_order_id, parent_entry_id, quantity)
                 VALUES (?1, ?2, ?3)",
                params![child, entry, taken],
            )?;
            left -= taken;
        }
    }
    if left > 0 {
        return Err(rusqlite::Error::InvalidParameterName(
            "bill_split_units_missing".into(),
        ));
    }
    Ok(())
}

/// Take the discounts the bill carries off the table's line, on the entry
/// that holds them.
#[cfg(feature = "hubrise")]
fn take_changes(conn: &Connection, child_line: i64, unit: &SplitUnits) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO order_price_changes
            (order_id, entry_id, line_id, grouping_id, change_id, name, scope, change_type,
             amount_cents)
         SELECT p.order_id, MAX(p.entry_id), p.line_id, p.grouping_id, p.change_id, p.name,
                p.scope, p.change_type,
                -(SELECT SUM(c.amount_cents) FROM order_price_changes c
                  WHERE c.line_id = ?2 AND c.grouping_id = p.grouping_id
                    AND c.change_id = p.change_id)
         FROM order_price_changes p
         WHERE p.line_id = ?1 AND EXISTS (
             SELECT 1 FROM order_price_changes c
             WHERE c.line_id = ?2 AND c.grouping_id = p.grouping_id
               AND c.change_id = p.change_id)
         GROUP BY p.order_id, p.line_id, p.grouping_id, p.change_id, p.name, p.scope,
                  p.change_type",
        params![unit.line_id, child_line],
    )?;
    Ok(())
}

/// The units sold on other bills, by journal entry of the table's order.
pub fn sold_units(conn: &Connection, parent: i64) -> rusqlite::Result<BTreeMap<i64, i32>> {
    let mut stmt = conn.prepare(
        "SELECT s.parent_entry_id, SUM(s.quantity)
         FROM bill_split_entries s
         JOIN bill_splits b ON b.child_order_id = s.child_order_id
         WHERE b.parent_order_id = ?1 GROUP BY s.parent_entry_id",
    )?;
    stmt.query_map(params![parent], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
}

/// The table's order a bill was taken from, settled or not.
pub fn parent_of(conn: &Connection, child: i64) -> rusqlite::Result<Option<i64>> {
    conn.query_row(
        "SELECT parent_order_id FROM bill_splits WHERE child_order_id = ?1",
        params![child],
        |r| r.get(0),
    )
    .optional()
}

/// The bill of this table still waiting for its payment, if any.
pub fn draft_of(conn: &Connection, parent: i64) -> rusqlite::Result<Option<i64>> {
    conn.query_row(
        "SELECT b.child_order_id FROM bill_splits b JOIN orders o ON o.id = b.child_order_id
         WHERE b.parent_order_id = ?1 AND b.settled_at IS NULL AND o.status = 'open'",
        params![parent],
        |r| r.get(0),
    )
    .optional()
}

/// Whether the order is a draft bill, or the table of one: its lines are
/// then fixed until the bill is paid or given up.
pub fn is_locked(conn: &Connection, order_id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (
             SELECT 1 FROM bill_splits b JOIN orders o ON o.id = b.child_order_id
             WHERE ?1 IN (b.child_order_id, b.parent_order_id)
               AND b.settled_at IS NULL AND o.status = 'open')",
        params![order_id],
        |r| r.get(0),
    )
}

/// Give up draft bills: `parent`'s, or every one at start-up. A draft with a
/// card payment (taken or unanswered) or a sale still being signed stays.
/// Returns how many were voided.
pub fn void_drafts(conn: &Connection, parent: Option<i64>) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE orders SET status = 'voided', closed_at = datetime('now')
         WHERE status = 'open'
           AND id IN (SELECT child_order_id FROM bill_splits
                      WHERE settled_at IS NULL AND (?1 IS NULL OR parent_order_id = ?1))
           AND NOT EXISTS (SELECT 1 FROM eft_payments p WHERE p.order_id = orders.id
                           AND p.status IN ('sent', 'unknown', 'approved'))
           AND NOT EXISTS (SELECT 1 FROM pending_signs s WHERE s.order_id = orders.id
                           AND s.status = 'open')",
        params![parent],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrate::run_migrations;
    use crate::queries::orders;
    use pos_core::order::OrderType;
    use pos_core::vat::VatCode;

    /// A table with 3 units of one product, entered as 2 then 1, all
    /// registered. Returns the order and its line.
    fn table() -> (Connection, i64, i64) {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, sort_order, active)
                VALUES (1, 1, 1000, 'B', 0, 1);",
        )
        .unwrap();
        let order = orders::create_order(&conn, OrderType::DineIn, Some(4), "00000000029")
            .unwrap()
            .id;
        let line = add(&conn, order, 2).unwrap();
        orders::update_order_line_quantity(&conn, line, 3).unwrap();
        (conn, order, line)
    }

    fn add(conn: &Connection, order_id: i64, quantity: i32) -> Result<i64, rusqlite::Error> {
        orders::add_order_line(
            conn,
            orders::NewOrderLine {
                order_id,
                menu_item_id: 1,
                quantity,
                unit_price_cents: 1000,
                vat_code: VatCode::B,
                name: "Maki",
                modifiers_json: None,
                department_id: "1",
                department_name: "Test",
            },
        )
        .map(|line| line.id)
    }

    /// The queries hold the lock themselves, whatever the command above
    /// them checked: neither the table nor the bill changes while the bill
    /// waits.
    #[test]
    fn no_line_changes_while_a_bill_waits() {
        let (conn, order, line) = table();
        let unit = SplitUnits {
            line_id: line,
            quantity: 1,
        };
        let bill = create_draft(&conn, order, &[unit]).unwrap();
        for id in [order, bill] {
            let refused = add(&conn, id, 1).unwrap_err();
            assert!(refused.to_string().contains("bill_split_open"), "{refused}");
        }
        let refused = orders::update_order_line_quantity(&conn, line, 1).unwrap_err();
        assert!(refused.to_string().contains("bill_split_open"), "{refused}");

        assert_eq!(void_drafts(&conn, Some(order)).unwrap(), 1);
        orders::update_order_line_quantity(&conn, line, 1).unwrap();
    }

    /// The units of a bill come off the latest addition first, the one a
    /// discount of the line sits on.
    #[test]
    fn a_bill_takes_the_latest_additions_first() {
        let (conn, order, line) = table();
        let entries: Vec<(i64, i32)> = conn
            .prepare("SELECT id, quantity FROM order_entries WHERE line_id = ?1 ORDER BY id")
            .unwrap()
            .query_map([line], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let [(first, 2), (second, 1)] = entries[..] else {
            panic!("two additions: {entries:?}");
        };
        let sell = |quantity| {
            let unit = SplitUnits {
                line_id: line,
                quantity,
            };
            let bill = create_draft(&conn, order, &[unit]).unwrap();
            settle(&conn, bill).unwrap();
            sold_units(&conn, order).unwrap()
        };
        assert_eq!(sell(1), BTreeMap::from([(second, 1)]));
        assert_eq!(sell(1), BTreeMap::from([(first, 1), (second, 1)]));
    }
}
