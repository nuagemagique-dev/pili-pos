use pos_fiscal::types::Mode;
use rusqlite::OptionalExtension;
use serde::Serialize;

use pos_core::order::{OrderStatus, OrderType};
use pos_fiscal::event::{build_order_input, build_pre_bill_input};
use pos_fiscal::fdm_client::{SignMutation, SignRequest};
use pos_fiscal::ticket::TicketDraft;
use pos_fiscal::types::EventLabel;

use crate::commands::access::{self, Access};
use crate::commands::bar_slip::SlipOutcome;
use crate::commands::errors;
use crate::commands::signing::{
    self, ArchiveSpec, BarSlip, Begin, Kind, Op, OrderBasis, PendingContext, Prepared, SignFailure,
    SignGuard,
};
use crate::state::AppState;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableInfo {
    pub table_number: i32,
    /// The zone letters of the table in the plan ("A"), `None` without zones.
    pub zone: Option<String>,
    /// The name a manager gave the zone ("Salle"), if any.
    pub zone_name: Option<String>,
    /// How the table is written on screen: "A-19" in a zone, "19" without
    /// one. The identifier of every signed request stays the number.
    pub label: String,
    /// The initial of the user who opened the order (UX audit T5), when
    /// the table is occupied.
    pub opened_by_initial: Option<String>,
    /// The covers (guests) set on the order, when the table is occupied and
    /// the operator set them. Local data, never signed.
    pub covers: Option<i32>,
    pub order_id: Option<i64>,
    pub total_cents: i64,
    pub line_count: i64,
    pub status: String,
    /// When the table's order was opened (UTC, RFC 3339).
    pub opened_at: Option<String>,
    /// A provisional bill was printed and the order has not changed since.
    pub pre_bill_printed: bool,
}

/// List tables with their current order status.
///
/// A table is only reported as **occupied** when its open order
/// contains at least one line. Empty open orders (typical after a
/// tap-and-walk-away) are treated as free so the `TablesView` doesn't
/// surface ghost "0.00 €" cards that add cognitive load for zero
/// informational value (UX Guide §2.1).
///
/// The tables are those of the table plan ([`super::table_plan`]), plus
/// any table left out of it that still has an open order, so no unpaid
/// order is hidden.
pub fn do_list_configured_tables(state: &AppState) -> Result<Vec<TableInfo>, String> {
    let mut numbers = super::table_plan::plan_numbers(state)?;
    {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let mut stmt = db
            .prepare(
                "SELECT DISTINCT o.table_number FROM orders o
                 JOIN order_lines ol ON ol.order_id = o.id
                 WHERE o.status = 'open' AND o.order_type = 'dine_in'
                   AND o.table_number IS NOT NULL",
            )
            .map_err(|e| e.to_string())?;
        let open: Vec<i32> = stmt
            .query_map([], |r| r.get(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        numbers.extend(open);
    }
    numbers.sort_unstable();
    numbers.dedup();
    list_tables_numbered(state, &numbers)
}

/// Tables 1 to `table_count`.
pub fn do_list_tables(state: &AppState, table_count: i32) -> Result<Vec<TableInfo>, String> {
    let numbers: Vec<i32> = (1..=table_count).collect();
    list_tables_numbered(state, &numbers)
}

/// The first letter of `name`, upper case: the badge of the server on a table card.
fn initial(name: &str) -> Option<String> {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
}

fn list_tables_numbered(state: &AppState, numbers: &[i32]) -> Result<Vec<TableInfo>, String> {
    // Read before the database lock below: both take it.
    let zones = super::table_plan::zone_by_table(state)?;
    let names = super::table_plan::zone_names(state)?;
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut tables = Vec::new();

    for &t in numbers {
        let zone = zones.get(&t).cloned();
        let zone_name = zone.as_ref().and_then(|z| names.get(z).cloned());
        let label = pos_core::table_plan::label(zone.as_deref(), i64::from(t));
        #[expect(clippy::type_complexity, reason = "one row of the query, read once")]
        let row: Option<(i64, i64, i64, String, bool, Option<String>, Option<i32>)> = db
            .query_row(
                "SELECT o.id, o.total_cents, COUNT(ol.id), o.created_at, o.pre_bill_at IS NOT NULL,
                        (SELECT u.name FROM users u WHERE u.insz = o.user_insz),
                        (SELECT c.covers FROM order_covers c WHERE c.order_id = o.id)
                 FROM orders o
                 LEFT JOIN order_lines ol ON ol.order_id = o.id
                 WHERE o.table_number = ?1 AND o.status = 'open'
                 GROUP BY o.id
                 HAVING COUNT(ol.id) > 0
                 ORDER BY o.id
                 LIMIT 1",
                rusqlite::params![t],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .optional()
            .map_err(errors::internal)?;

        tables.push(match row {
            Some((order_id, total, count, opened_at, pre_bill_printed, opener, covers)) => {
                TableInfo {
                    table_number: t,
                    zone,
                    zone_name,
                    label,
                    opened_by_initial: opener.as_deref().and_then(initial),
                    covers,
                    order_id: Some(order_id),
                    total_cents: total,
                    line_count: count,
                    status: "occupied".to_string(),
                    opened_at: Some(opened_at),
                    pre_bill_printed,
                }
            }
            None => TableInfo {
                table_number: t,
                zone,
                zone_name,
                label,
                opened_by_initial: None,
                covers: None,
                order_id: None,
                total_cents: 0,
                line_count: 0,
                status: "free".to_string(),
                opened_at: None,
                pre_bill_printed: false,
            },
        });
    }

    Ok(tables)
}

/// An open takeaway with at least one line: a direct sale not paid yet.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeawayInfo {
    pub order_id: i64,
    pub total_cents: i64,
    pub line_count: i64,
    pub created_at: String,
    /// The number of the day (`E-61`), when the takeaway has one.
    pub number: Option<i64>,
    /// `E-61`: the number as every screen writes it.
    pub label: Option<String>,
    /// The customer name, when the operator entered one.
    pub customer_name: Option<String>,
    /// Sent to the kitchen, paid when the customer collects it.
    pub pay_on_collection: bool,
    /// When the customer comes (`HH:MM`), if known.
    pub pickup_time: Option<String>,
}

/// The takeaways left open (nothing is registered for them until they
/// are paid, save those paid on collection): the Tables screen lists them
/// so each one ends in a sale or is closed unpaid (FAQ Q205). Empty drafts
/// are left out; one paid on collection and emptied after the kitchen got it
/// stays, until it is closed with an N of 0,00 EUR. The ones to collect come first, by pickup time (without a
/// time last), then the drafts, oldest first.
pub fn do_list_open_takeaways(state: &AppState) -> Result<Vec<TakeawayInfo>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare(
            "SELECT o.id, o.total_cents, COUNT(ol.id), o.created_at, t.number, t.customer_name,
                    COALESCE(t.pay_on_collection, 0) AS collect, t.pickup_time
             FROM orders o
             LEFT JOIN order_lines ol ON ol.order_id = o.id
             LEFT JOIN takeaway_tags t ON t.order_id = o.id
             WHERE o.order_type = 'takeaway' AND o.status = 'open'
               AND o.hubrise_order_id IS NULL
             GROUP BY o.id
             HAVING COUNT(ol.id) > 0 OR (collect = 1 AND EXISTS (
                 SELECT 1 FROM fiscal_events WHERE order_id = o.id))
             ORDER BY collect DESC, t.pickup_time IS NULL, t.pickup_time, o.id",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            let number: Option<i64> = r.get(4)?;
            Ok(TakeawayInfo {
                order_id: r.get(0)?,
                total_cents: r.get(1)?,
                line_count: r.get(2)?,
                created_at: r.get(3)?,
                number,
                label: number.map(super::takeaway::label),
                customer_name: r.get(5)?,
                pay_on_collection: r.get(6)?,
                pickup_time: r.get(7)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

/// Register what was ordered at a table since the last registration
/// (event P, "vente interrompue", POS description v2.2 §1.3): the
/// order's journal entries not yet transmitted, corrections included,
/// in chronological order. A no-op when nothing changed. The UI calls
/// it when the operator leaves a table. Once signed, the new lines go
/// to the bar / kitchen slip; the result says what became of it.
pub async fn do_sign_table_order(state: &AppState, order_id: i64) -> Result<SlipOutcome, String> {
    let operator = access::operator(state, Access::Staff)?;
    let op = Op::new(Kind::TableOrder, order_id);
    let guard = match signing::begin(state, &op).await? {
        Begin::Fresh(guard) => guard,
        Begin::AlreadyDone(recovered) => {
            return Ok(recovered
                .follow_up
                .slip
                .unwrap_or(SlipOutcome::NothingToPrint));
        }
    };
    let config = state.config.lock().map_err(|e| e.to_string())?.clone();
    let registered = sign_table_order_locked(state, &guard, &config, order_id, &operator).await?;
    drop(guard);
    Ok(print_registered(state, &config, registered).await)
}

/// An order's entries registered by a P, to print on the bar slip.
pub(crate) type Registered = Option<(PendingContext, signing::Committed)>;

/// Register the order's unsent entries (event P) in `operator`'s name.
/// `None` when nothing changed since the last registration.
pub(crate) async fn sign_table_order_locked(
    state: &AppState,
    guard: &SignGuard<'_>,
    config: &pos_core::config::PosConfig,
    order_id: i64,
    operator: &pos_core::user::User,
) -> Result<Registered, String> {
    let (mut order, entries, bp_id, pickup) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let order = pos_db::queries::orders::get_order(&db, order_id).map_err(|e| e.to_string())?;
        let entries = pos_db::queries::orders::get_unsent_order_entries(&db, order_id)
            .map_err(|e| e.to_string())?;
        let bp = super::booking(&db, guard, config)?;
        let pickup = super::takeaway::pickup_cost_center(&db, &order)?;
        (order, entries, bp, pickup)
    };

    // A takeaway is a direct sale: it stays a draft until it is paid
    // (or closed unpaid) and ends in an N event, never a P (FAQ Q205). One
    // paid on collection is an interrupted sale instead (POS description
    // v2.2 §1.3): P now, N when it is paid.
    if order.order_type == OrderType::Takeaway && pickup.is_none() {
        return Err(errors::TAKEAWAY_NOT_REGISTERED.into());
    }
    let Some(last_entry) = entries.last() else {
        return Ok(None);
    };
    order.user_insz = operator.insz.clone();
    if order.status != OrderStatus::Open {
        return Err(errors::ORDER_NOT_OPEN.into());
    }
    {
        let db = state.db.lock().map_err(errors::internal)?;
        super::training::refuse_other_mode(&db, order_id, config.training_mode)?;
    }

    let label = EventLabel::P.in_mode(Mode::from(config.training_mode));
    let ticket_number = super::peek_ticket_number(state, guard, label)?;
    let mut order_input = build_order_input(
        config,
        &state.identity,
        &order,
        &entries,
        ticket_number,
        &bp_id,
    );
    if let Some(cost_center) = pickup {
        order_input.cost_center = cost_center;
    }
    // A till discount: the changes of each entry, and the reason on the
    // corrections of a PRICE_CHANGE pair.
    #[cfg(feature = "hubrise")]
    {
        let (entry_changes, pair_entries) = {
            let db = state.db.lock().map_err(|e| e.to_string())?;
            (
                super::price_changes::load(&db, order_id)?.0,
                pos_db::queries::till_discounts::price_change_entry_ids(&db, order_id)
                    .map_err(|e| e.to_string())?,
            )
        };
        pos_fiscal::price_change::apply(&mut order_input.transaction, &entries, &entry_changes);
        pos_fiscal::price_change::mark_price_change_reason(
            &mut order_input.transaction,
            &entries,
            &pair_entries,
        );
    }
    let request = SignRequest::new(
        SignMutation::Order,
        &order_input,
        Mode::from(config.training_mode),
    )
    .map_err(errors::internal)?;
    let context = PendingContext::TableOrder {
        bar_slip: BarSlip {
            operator_insz: order.user_insz.clone(),
            table_number: order.table_number,
        },
    };
    let prepared = Prepared {
        op: Op::new(Kind::TableOrder, order_id),
        request,
        label,
        first_ticket_no: ticket_number,
        events: vec![ArchiveSpec {
            order_id: Some(order_id),
            user_insz: order.user_insz.clone(),
            request_json: serde_json::to_string(&order_input).map_err(|e| e.to_string())?,
            sent_entries: Some((order_id, last_entry.id)),
        }],
        order_id: Some(order_id),
        user_insz: order.user_insz.clone(),
        context: context.clone(),
    };
    let committed = signing::sign(state, guard, config, prepared)
        .await
        .map_err(|f| f.error)?;
    Ok(Some((context, committed)))
}

/// The bar / kitchen slip of what a P registered.
pub(crate) async fn print_registered(
    state: &AppState,
    config: &pos_core::config::PosConfig,
    registered: Registered,
) -> SlipOutcome {
    match registered {
        Some((context, committed)) => {
            signing::follow_up(state, config, &context, &committed, signing::Drawer::Leave)
                .await
                .slip
                .unwrap_or(SlipOutcome::NothingToPrint)
        }
        None => SlipOutcome::NothingToPrint,
    }
}

/// Send a signPreBill (provisional bill P event).
///
/// Provisional bill ("addition provisoire", §1.4): the consolidated
/// order, printed PRO FORMA. Entries not yet registered are sent as an
/// order first, since a pre-bill may not add or change lines; the
/// result is the bar / kitchen slip of those entries. A line added in
/// between is registered too, before the bill that shows it.
pub async fn do_sign_pre_bill(state: &AppState, order_id: i64) -> Result<SlipOutcome, String> {
    let operator = access::operator(state, Access::Cashier)?;
    let op = Op::new(Kind::PreBill, order_id);
    let guard = match signing::begin(state, &op).await? {
        Begin::Fresh(guard) => guard,
        // Answered late: its follow-up printed it.
        Begin::AlreadyDone(_) => return Ok(SlipOutcome::NothingToPrint),
    };
    let config = state.config.lock().map_err(|e| e.to_string())?.clone();
    // A provisional bill belongs to a table: a takeaway goes to the payment,
    // whether it was sent to the kitchen before or not.
    {
        let db = state.db.lock().map_err(errors::internal)?;
        let order = pos_db::queries::orders::get_order(&db, order_id).map_err(errors::internal)?;
        if order.order_type == OrderType::Takeaway {
            return Err(errors::TAKEAWAY_NOT_REGISTERED.into());
        }
        super::bill_split::refuse_locked(&db, order_id)?;
    }
    let mut registered = Vec::new();
    let mut reads = 0;
    let pre_bill = loop {
        reads += 1;
        match sign_table_order_locked(state, &guard, &config, order_id, &operator).await {
            Ok(new) => registered.extend(new),
            Err(e) => break Err(e),
        }
        let bill =
            sign_pre_bill_locked(state, &guard, &config, order_id, &operator, op.clone()).await;
        match bill {
            Err(f) if f.order_changed && reads < signing::ORDER_READS => {}
            bill => break bill.map_err(|f| f.error),
        }
    };
    drop(guard);

    // What was registered goes to the kitchen, bill or no bill.
    let mut slip = SlipOutcome::NothingToPrint;
    for new in registered {
        let printed = print_registered(state, &config, Some(new)).await;
        if !matches!(slip, SlipOutcome::Failed | SlipOutcome::NoPrinter) {
            slip = printed;
        }
    }
    let (context, committed) = pre_bill?;
    signing::follow_up(state, &config, &context, &committed, signing::Drawer::Leave).await;
    Ok(slip)
}

async fn sign_pre_bill_locked(
    state: &AppState,
    guard: &SignGuard<'_>,
    config: &pos_core::config::PosConfig,
    order_id: i64,
    operator: &pos_core::user::User,
    op: Op,
) -> Result<(PendingContext, signing::Committed), SignFailure> {
    let (mut order, basis, lines, bp_id) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let order = pos_db::queries::orders::get_order(&db, order_id).map_err(|e| e.to_string())?;
        super::training::refuse_other_mode(&db, order_id, config.training_mode)?;
        let basis = OrderBasis::of(&db, &order)?;
        let unregistered = pos_db::queries::orders::get_unsent_order_entries(&db, order_id)
            .map_err(errors::internal)?;
        if !unregistered.is_empty() {
            // Added since the order was registered.
            return Err(SignFailure::order_changed());
        }
        let lines =
            pos_db::queries::orders::get_order_lines(&db, order_id).map_err(|e| e.to_string())?;
        let bp = super::booking(&db, guard, config)?;
        (order, basis, lines, bp)
    };
    // The consolidated lines' discounts (a till discount): the pre-bill
    // shows the net amounts.
    #[cfg(feature = "hubrise")]
    let line_changes = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        super::price_changes::load(&db, order_id)?.1
    };
    #[cfg(not(feature = "hubrise"))]
    let line_changes = pos_fiscal::price_change::LineChanges::new();
    order.user_insz = operator.insz.clone();
    if lines.is_empty() {
        return Err(errors::ORDER_NO_LINES.to_string().into());
    }

    let label = EventLabel::P.in_mode(Mode::from(config.training_mode));
    let ticket_number = super::peek_ticket_number(state, guard, label)?;
    #[cfg_attr(
        not(feature = "hubrise"),
        expect(unused_mut, reason = "only the HubRise price changes mutate it")
    )]
    let mut pre_bill = build_pre_bill_input(
        config,
        &state.identity,
        &order,
        &lines,
        ticket_number,
        &bp_id,
    );
    pos_fiscal::price_change::apply(&mut pre_bill.transaction, &lines, &line_changes);
    let request = SignRequest::new(
        SignMutation::PreBill,
        &pre_bill,
        Mode::from(config.training_mode),
    )
    .map_err(errors::internal)?;

    let operator_name = super::operator_name(state, &order.user_insz);
    // Each line, then its discounts.
    let ticket_lines = pos_fiscal::price_change::ticket_lines(&lines, &line_changes);
    let context = PendingContext::PreBill {
        order_id,
        ticket: TicketDraft::new(
            config,
            ticket_lines,
            vec![],
            pos_core::money::eur(order.total_cents),
            &operator_name,
        ),
    };
    let prepared = Prepared {
        op,
        request,
        label,
        first_ticket_no: ticket_number,
        events: vec![ArchiveSpec {
            order_id: Some(order_id),
            user_insz: order.user_insz.clone(),
            request_json: serde_json::to_string(&pre_bill).map_err(|e| e.to_string())?,
            sent_entries: None,
        }],
        order_id: Some(order_id),
        user_insz: order.user_insz.clone(),
        context: context.clone(),
    };
    let committed = signing::sign_if_unchanged(state, guard, config, prepared, Some(basis)).await?;
    Ok((context, committed))
}
