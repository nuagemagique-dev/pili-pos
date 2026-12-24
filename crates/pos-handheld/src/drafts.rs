//! The draft of each table: lines kept on this device until the till has
//! them.
//!
//! A send is written down with its `request_id` before it leaves. Until its
//! result is known the draft is locked and only the same request may go out
//! again, so the kitchen never gets the lines twice.

use std::sync::Arc;

use chrono::Utc;
use pos_lan_types::{
    MAX_SEND_LINES, MenuProduct, MenuReply, NewLine as WireLine, RequestState, RequestStatusReply,
    SendReply, SendRequest, codes,
};
use uuid::Uuid;

use crate::core::{Core, lock};
use crate::error::{ErrorView, HandheldError, local};
use crate::store::{self, DraftRow, SendState, StoredLine};
use crate::till::{Patience, Request};
use crate::types::{ClientEvent, DraftLine, DraftState, DraftView, NewLine, SendView};

/// The engine's limit (`KITCHEN_NOTE_MAX`).
const NOTE_MAX_CHARS: usize = 60;

/// Codes that mean this device's menu is out of date.
const MENU_CODES: [&str; 4] = [
    "product_sold_out",
    "product_unavailable",
    "modifier_unknown",
    "modifier_count",
];

impl Core {
    pub(crate) fn draft(&self, table: i32) -> Result<DraftView, HandheldError> {
        let row = self.store.read(|db| store::draft(db, table))?;
        Ok(self.draft_view(row))
    }

    pub(crate) fn draft_view(&self, row: DraftRow) -> DraftView {
        let menu = lock(&self.menu).clone();
        let lines: Vec<_> = row
            .lines
            .into_iter()
            .map(|line| line_view(line, menu.as_deref()))
            .collect();
        DraftView {
            table: row.table,
            estimate_cents: lines
                .iter()
                .fold(0, |sum: i64, line| sum.saturating_add(line.total_cents)),
            lines,
            state: match row.state {
                SendState::Editing => DraftState::Editing,
                SendState::Sending => DraftState::Sending,
                SendState::Unconfirmed => DraftState::Unconfirmed,
            },
        }
    }

    /// Change the draft of `table` unless a send locks it.
    fn edit(
        &self,
        table: i32,
        change: impl FnOnce(&mut Vec<StoredLine>) -> Result<(), HandheldError>,
    ) -> Result<DraftView, HandheldError> {
        let row = self.store.write(|tx| {
            let mut row = store::draft(tx, table)?;
            if row.state != SendState::Editing {
                return Err(HandheldError::local(local::DRAFT_LOCKED));
            }
            change(&mut row.lines)?;
            store::save_draft(tx, &row)?;
            Ok(row)
        })?;
        Ok(self.draft_view(row))
    }

    pub(crate) fn draft_add(&self, table: i32, line: NewLine) -> Result<DraftView, HandheldError> {
        let menu = lock(&self.menu).clone();
        let new = checked_line(menu.as_deref(), line)?;
        self.edit(table, |lines| {
            let same = lines.iter_mut().find(|line| {
                line.product_id == new.product_id
                    && line.option_ids == new.option_ids
                    && line.note == new.note
            });
            if let Some(line) = same {
                line.quantity = line.quantity.saturating_add(new.quantity);
            } else if lines.len() < MAX_SEND_LINES {
                lines.push(new);
            } else {
                return Err(HandheldError::refused(codes::TOO_LARGE));
            }
            Ok(())
        })
    }

    pub(crate) fn draft_set_quantity(
        &self,
        table: i32,
        key: &str,
        quantity: i32,
    ) -> Result<DraftView, HandheldError> {
        self.edit(table, |lines| {
            if quantity < 0 {
                return Err(HandheldError::refused("quantity_positive"));
            }
            if quantity == 0 {
                lines.retain(|line| line.key != key);
            } else {
                line_mut(lines, key)?.quantity = quantity;
            }
            Ok(())
        })
    }

    pub(crate) fn draft_set_note(
        &self,
        table: i32,
        key: &str,
        note: Option<String>,
    ) -> Result<DraftView, HandheldError> {
        let note = clean_note(note)?;
        self.edit(table, |lines| {
            line_mut(lines, key)?.note = note;
            Ok(())
        })
    }

    pub(crate) fn draft_clear(&self, table: i32) -> Result<(), HandheldError> {
        self.edit(table, |lines| {
            lines.clear();
            Ok(())
        })?;
        Ok(())
    }

    // ── Sending ──

    fn send_lock(&self, table: i32) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(lock(&self.send_locks).entry(table).or_default())
    }

    pub(crate) async fn draft_send(&self, table: i32) -> Result<SendView, HandheldError> {
        let request_of = |core: &Self| {
            core.store
                .read(|db| Ok(store::draft(db, table)?.request_id))
        };
        let waiting_for = request_of(self)?;
        let one_at_a_time = self.send_lock(table);
        let _guard = one_at_a_time.lock().await;
        // The send this caller saw pending may have ended while it waited.
        if let Some(request_id) = waiting_for
            && let Some((sent, view)) = lock(&self.last_sent).get(&table)
            && *sent == request_id
        {
            return Ok(view.clone());
        }
        let result = self.send_once(table).await;
        if result.is_err() {
            // Resent by itself if it is unconfirmed now.
            self.wake_sends.notify_one();
        }
        result
    }

    /// Send the draft, or the same request again. The caller holds the
    /// table's send lock.
    async fn send_once(&self, table: i32) -> Result<SendView, HandheldError> {
        self.till()?;
        self.session()?;
        let before = self.store.read(|db| store::draft(db, table))?;
        if before.state == SendState::Editing && before.lines.is_empty() {
            // Nothing to add, but the FDM may still have to sign what is
            // on the order.
            let order = self.table_order(table).await?.order;
            if !order.is_some_and(|order| order.unregistered) {
                return Err(HandheldError::local(local::DRAFT_EMPTY));
            }
        }
        let (request, attempt) = self.begin_send(table)?;
        let post = Request::post("/orders/send", &request)?
            .by_user()
            .patience(Patience::Slow);
        match self.call::<SendReply>(post).await {
            Ok(reply) => {
                let order = &reply.order;
                self.remember_place(order.order_id, order.table_number, &order.label);
                lock(&self.pre_bills).remove(&order.order_id);
                let view = SendView::from(reply);
                self.store
                    .write(|tx| store::save_draft(tx, &DraftRow::empty(table)))?;
                lock(&self.last_sent).insert(table, (request.request_id, view.clone()));
                Ok(view)
            }
            Err(error) => {
                self.send_failed(table, &request.request_id, attempt, &error)
                    .await?;
                Err(error)
            }
        }
    }

    /// Write the send down before it leaves.
    fn begin_send(&self, table: i32) -> Result<(SendRequest, Attempt), HandheldError> {
        self.store.write(|tx| {
            let mut row = store::draft(tx, table)?;
            let attempt = if row.state == SendState::Editing {
                Attempt::First
            } else {
                Attempt::Again
            };
            let request_id = row
                .request_id
                .get_or_insert_with(|| Uuid::new_v4().to_string())
                .clone();
            row.first_sent_at.get_or_insert_with(Utc::now);
            row.state = SendState::Sending;
            store::save_draft(tx, &row)?;
            let lines = row.lines.into_iter().map(|line| WireLine {
                product_id: line.product_id,
                quantity: line.quantity,
                option_ids: line.option_ids,
                note: line.note,
            });
            let request = SendRequest {
                request_id,
                table_number: table,
                lines: lines.collect(),
            };
            Ok((request, attempt))
        })
    }

    /// Unlock the draft only when the till certainly does not have the
    /// lines: the first try was refused, or the till says it does not know
    /// the request.
    async fn send_failed(
        &self,
        table: i32,
        request_id: &str,
        attempt: Attempt,
        error: &HandheldError,
    ) -> Result<(), HandheldError> {
        let uncertain = error.is_uncertain() || error.code() == Some(codes::FDM);
        let unlocked = !uncertain
            && (attempt == Attempt::First
                || self.request_state(request_id).await == Ok(RequestState::Unknown));
        self.store.write(|tx| {
            let mut row = store::draft(tx, table)?;
            if unlocked {
                row.unlock();
            } else {
                row.state = SendState::Unconfirmed;
            }
            store::save_draft(tx, &row)
        })?;
        if error.code().is_some_and(|code| MENU_CODES.contains(&code)) {
            lock(&self.menu_rev).take();
            self.events.push(ClientEvent::MenuChanged);
        }
        Ok(())
    }

    async fn request_state(&self, request_id: &str) -> Result<RequestState, HandheldError> {
        let reply: RequestStatusReply = self
            .call(Request::get(format!("/requests/{request_id}")))
            .await?;
        Ok(reply.state)
    }

    /// Give an unconfirmed draft back to the waiter, when the till does not
    /// know the request.
    pub(crate) async fn draft_unlock(&self, table: i32) -> Result<DraftView, HandheldError> {
        let one_at_a_time = self.send_lock(table);
        let _guard = one_at_a_time.lock().await;
        let mut row = self.store.read(|db| store::draft(db, table))?;
        if row.state == SendState::Editing {
            return Ok(self.draft_view(row));
        }
        if let Some(request_id) = &row.request_id
            && self.request_state(request_id).await? != RequestState::Unknown
        {
            return Err(HandheldError::local(local::DRAFT_LOCKED));
        }
        row.unlock();
        self.store.write(|tx| store::save_draft(tx, &row))?;
        Ok(self.draft_view(row))
    }

    /// The tables whose unconfirmed draft is still resent by itself.
    pub(crate) fn drafts_to_resend(&self) -> Result<Vec<i32>, HandheldError> {
        let now = Utc::now();
        let in_window = |row: &DraftRow| {
            row.first_sent_at.is_some_and(|at| {
                // A negative age: the clock was set back.
                now.signed_duration_since(at)
                    .to_std()
                    .map_or(true, |age| age < self.timings.resend_window)
            })
        };
        let drafts = self.store.read(store::drafts)?;
        Ok(drafts
            .iter()
            .filter(|row| row.state == SendState::Unconfirmed && in_window(row))
            .map(|row| row.table)
            .collect())
    }

    /// One automatic resend.
    pub(crate) async fn resend(&self, table: i32) -> Result<(), HandheldError> {
        let one_at_a_time = self.send_lock(table);
        let _guard = one_at_a_time.lock().await;
        let state = |core: &Self| core.store.read(|db| Ok(store::draft(db, table)?.state));
        if state(self)? != SendState::Unconfirmed {
            return Ok(());
        }
        if let Err(error) = self.send_once(table).await {
            tracing::info!(table, %error, "resend");
        }
        if state(self)? != SendState::Unconfirmed {
            self.events.push(ClientEvent::TablesChanged);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attempt {
    First,
    Again,
}

fn line_mut<'a>(
    lines: &'a mut [StoredLine],
    key: &str,
) -> Result<&'a mut StoredLine, HandheldError> {
    lines
        .iter_mut()
        .find(|line| line.key == key)
        .ok_or_else(|| HandheldError::local(codes::NOT_FOUND))
}

fn clean_note(note: Option<String>) -> Result<Option<String>, HandheldError> {
    let note = note
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    match &note {
        Some(text) if text.chars().count() > NOTE_MAX_CHARS => {
            Err(HandheldError::refused("note_too_long"))
        }
        // The till also refuses what its printer cannot print.
        Some(text) if text.chars().any(char::is_control) => {
            Err(HandheldError::refused("note_unprintable"))
        }
        _ => Ok(note),
    }
}

fn find_product(menu: &MenuReply, id: i64) -> Option<(&pos_lan_types::MenuCategory, &MenuProduct)> {
    menu.categories.iter().find_map(|category| {
        let product = category.products.iter().find(|p| p.id == id)?;
        Some((category, product))
    })
}

/// The price of one, with `option_ids`.
fn unit_cents(product: &MenuProduct, option_ids: &[i64]) -> i64 {
    let options = product.groups.iter().flat_map(|group| &group.options);
    options.fold(product.price_cents, |sum, option| {
        option_ids
            .iter()
            .filter(|id| **id == option.id)
            .fold(sum, |sum, _| sum.saturating_add(option.price_cents))
    })
}

/// The line as stored, refused by the rules of the engine
/// (`commands/modifiers.rs`) as far as the menu tells.
fn checked_line(menu: Option<&MenuReply>, line: NewLine) -> Result<StoredLine, HandheldError> {
    let refused = |error: ErrorView| Err(HandheldError::Server { error });
    if line.quantity < 1 {
        return Err(HandheldError::refused("quantity_positive"));
    }
    let note = clean_note(line.note)?;
    let Some((category, product)) = menu.and_then(|menu| find_product(menu, line.product_id))
    else {
        return refused(ErrorView::new("product_unavailable").with("product", line.product_id));
    };
    if product.sold_out {
        return refused(ErrorView::new("product_sold_out").with("product", &product.names.name));
    }
    let mut option_ids = line.option_ids;
    option_ids.sort_unstable();
    let mut options = Vec::with_capacity(option_ids.len());
    for group in &product.groups {
        let before = options.len();
        for option in &group.options {
            let times = option_ids.iter().filter(|id| **id == option.id).count();
            options.extend(std::iter::repeat_n(option.names.clone().into(), times));
        }
        let count = i64::try_from(options.len() - before).unwrap_or(i64::MAX);
        if count < group.min || group.max.is_some_and(|max| count > max) {
            let max = group.max.map_or_else(|| "-".to_owned(), |m| m.to_string());
            return refused(
                ErrorView::new("modifier_count")
                    .with("group", &group.names.name)
                    .with("min", group.min)
                    .with("max", max),
            );
        }
    }
    if options.len() != option_ids.len() {
        return refused(ErrorView::new("modifier_unknown"));
    }
    Ok(StoredLine {
        key: Uuid::new_v4().to_string(),
        product_id: product.id,
        quantity: line.quantity,
        unit_cents: unit_cents(product, &option_ids),
        option_ids,
        note,
        names: product.names.clone().into(),
        code: product.code.clone(),
        category: Some(category.names.clone().into()),
        options,
    })
}

fn line_view(line: StoredLine, menu: Option<&MenuReply>) -> DraftLine {
    let product = menu.and_then(|menu| find_product(menu, line.product_id));
    let unit = product.map_or(line.unit_cents, |(_, p)| unit_cents(p, &line.option_ids));
    DraftLine {
        total_cents: unit.saturating_mul(line.quantity.into()),
        // Without any menu nothing is known: no alarm.
        sold_out: menu.is_some() && product.is_none_or(|(_, p)| p.sold_out),
        key: line.key,
        product_id: line.product_id,
        names: line.names,
        code: line.code,
        category: line.category,
        quantity: line.quantity,
        option_ids: line.option_ids,
        options: line.options,
        note: line.note,
    }
}
