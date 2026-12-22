//! The favourites tab of the order screen (UX audit C12): the first tab,
//! before the categories, with the products the staff reach for most.
//!
//! Two modes, a per-installation setting (key `favourites` of the owner
//! settings store, so every change is logged in the append-only
//! `owner_settings_log`):
//!
//! - `top_sold` (the default): the 18 best sellers of the last 30 booking
//!   days, computed from the archived signed sales (the same N events the
//!   sales report reads, refunds counted negative, training left out). The
//!   places are fixed (UX study 2026-12-22): staff tap where a product was the
//!   last time, so the ranking (cached, migration 92) is computed again only
//!   on a new business day or after a Z, a product that is still among the 18
//!   keeps its place, and a new one takes the place of one that left. While
//!   the tab is not full it also grows once an hour, at its end. A sold-out
//!   product stays at its place, marked "Épuisé" as in its category; one that
//!   is not on sale any more (inactive, off the grid, in a category that is
//!   switched off) gives its place to the next best seller.
//! - `selection`: the products a manager starred in the menu editor, in the
//!   order they were added. A sold-out product stays in the list, marked
//!   "Épuisé" like in its category; one whose category is switched off is not
//!   shown, as on the category tabs.
//!
//! The tab is empty (and the UIs hide it) when there is nothing to show.
//! Any logged-in operator reads, only a manager changes the setting.
//!
//! Local data, never fiscal: the setting and the cache feed a tab of the
//! screen and nothing else. A product is added through the same order
//! commands as from a category, so no signed request, ticket or export
//! changes (`tests/favourites.rs` proves it).

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::NaiveDate;
use pos_core::menu::MenuItem;
use pos_db::queries::reports::{self as report_queries, PeriodZ};
use pos_db::queries::{favourites as cache, menu as menu_queries};
use pos_fiscal::archive;
use pos_fiscal::report_totals::ReportEvent;
use pos_fiscal::types::EventLabel;
use serde::{Deserialize, Serialize};

use crate::commands::access::{self, Access};
use crate::commands::errors;
use crate::commands::owner_settings;
use crate::state::AppState;

/// The key of the favourites in the owner settings store.
pub const KEY_FAVOURITES: &str = "favourites";

/// How many products the "most sold" tab shows.
pub const TOP_SOLD_COUNT: usize = 18;

/// How many booking days the ranking looks back over (today included).
pub const WINDOW_DAYS: i64 = 30;

/// The most products a manager's selection holds.
pub const MAX_SELECTION: usize = 30;

/// How many ranked products are kept in the cache: enough to fill the 18
/// places when some of the best sellers are not on sale.
const CACHED_RANKS: usize = 100;

/// While the tab is not full, how old the ranking may get before it is
/// computed again, in minutes.
const GROW_AFTER_MINUTES: f64 = 60.0;

/// The system product that sells a gift voucher: never a favourite.
const GIFT_VOUCHER_ITEM_ID: i64 = 990_001;

/// Where the tab takes its products from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FavouritesMode {
    /// The best sellers of the last 30 days.
    #[default]
    TopSold,
    /// The manager's own list.
    Selection,
}

/// The favourites setting of this installation.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FavouritesSettings {
    /// Which list the tab shows.
    #[serde(default)]
    pub mode: FavouritesMode,
    /// The manager's selection (product ids) in the order they were added.
    /// Kept while the mode is `top_sold`, so switching back loses nothing.
    #[serde(default)]
    pub selection: Vec<i64>,
}

/// The setting, for any logged-in operator.
pub fn do_get_favourites_settings(state: &AppState) -> Result<FavouritesSettings, String> {
    access::operator(state, Access::Staff)?;
    let db = state.db.lock().map_err(errors::internal)?;
    owner_settings::get::<FavouritesSettings>(&db, KEY_FAVOURITES)
}

/// Whether `id` is a product the menu knows and a favourite may point to.
fn is_known_product(db: &rusqlite::Connection, id: i64) -> Result<bool, String> {
    if id == GIFT_VOUCHER_ITEM_ID {
        return Ok(false);
    }
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM menu_items WHERE id = ?1)",
        [id],
        |r| r.get::<_, i32>(0),
    )
    .map(|v| v != 0)
    .map_err(errors::internal)
}

/// Check a selection: known products, a repeat keeps its first place, at
/// most [`MAX_SELECTION`].
fn clean_selection(db: &rusqlite::Connection, ids: &[i64]) -> Result<Vec<i64>, String> {
    let mut selection: Vec<i64> = Vec::new();
    for id in ids {
        if selection.contains(id) {
            continue;
        }
        if !is_known_product(db, *id)? {
            return Err(errors::FAVOURITES_INVALID.to_string());
        }
        selection.push(*id);
    }
    if selection.len() > MAX_SELECTION {
        return Err(errors::coded(
            errors::FAVOURITES_TOO_MANY,
            &[("max", &MAX_SELECTION)],
        ));
    }
    Ok(selection)
}

/// Store the setting (managers only): the mode and the selection in its
/// order. Returns it as stored.
pub fn do_set_favourites_settings(
    state: &AppState,
    input: FavouritesSettings,
) -> Result<FavouritesSettings, String> {
    let operator = access::operator(state, Access::Admin)?;
    let db = state.db.lock().map_err(errors::internal)?;
    let stored = FavouritesSettings {
        mode: input.mode,
        selection: clean_selection(&db, &input.selection)?,
    };
    owner_settings::set(&db, KEY_FAVOURITES, &stored, Some(&operator.insz))?;
    Ok(stored)
}

/// Star or unstar one product (managers only): a starred product joins the
/// end of the selection, an unstarred one leaves it. Starring a product that
/// is already in the list changes nothing. Works whatever the mode is.
/// Returns the setting as stored.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "the star toggle: the flag is part of the command's wire form"
)]
pub fn do_set_favourite(
    state: &AppState,
    menu_item_id: i64,
    favourite: bool,
) -> Result<FavouritesSettings, String> {
    let operator = access::operator(state, Access::Admin)?;
    let db = state.db.lock().map_err(errors::internal)?;
    let mut settings = owner_settings::get::<FavouritesSettings>(&db, KEY_FAVOURITES)?;
    if favourite {
        if !is_known_product(&db, menu_item_id)? {
            return Err(errors::FAVOURITES_INVALID.to_string());
        }
        if !settings.selection.contains(&menu_item_id) {
            settings.selection.push(menu_item_id);
        }
        if settings.selection.len() > MAX_SELECTION {
            return Err(errors::coded(
                errors::FAVOURITES_TOO_MANY,
                &[("max", &MAX_SELECTION)],
            ));
        }
    } else {
        settings.selection.retain(|id| *id != menu_item_id);
    }
    owner_settings::set(&db, KEY_FAVOURITES, &settings, Some(&operator.insz))?;
    Ok(settings)
}

/// The net units of each product sold in the booking days `from..=to`, read
/// from the archived N events (refunds negative). A weighed line counts as
/// one unit, whatever its weight.
fn units_sold(
    db: &rusqlite::Connection,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<BTreeMap<i64, i64>, String> {
    let periods: Vec<PeriodZ> =
        report_queries::periods_with_z(db, &from.to_string(), &to.to_string())
            .map_err(errors::internal)?;
    let mut units: BTreeMap<i64, i64> = BTreeMap::new();
    for period in &periods {
        for archived in archive::events_in_booking_period(db, &period.period_id)
            .map_err(errors::internal)?
            .iter()
            .filter(|e| e.event_type == EventLabel::N)
        {
            let Some(event) = ReportEvent::from_archive(archived) else {
                continue;
            };
            if !event.has_transaction() {
                continue;
            }
            for line in event.lines() {
                let product = &line["mainProduct"];
                let Some(id) = product["productId"]
                    .as_str()
                    .and_then(|s| s.parse::<i64>().ok())
                else {
                    continue;
                };
                let quantity = errors::archived_milli(&product["quantity"], "quantity")?;
                let counted = if product["quantityType"] == "KILOGRAM" {
                    quantity.signum() * 1000
                } else {
                    quantity
                };
                *units.entry(id).or_default() += counted;
            }
        }
    }
    Ok(units)
}

/// Compute the ranking of the last 30 booking days now: product id and
/// thousandths of units, best first (ties: the lower id first), only
/// products sold on balance.
fn compute_ranking(state: &AppState, db: &rusqlite::Connection) -> Result<Vec<(i64, i64)>, String> {
    let day_end_hour = state.config.lock().map_err(errors::internal)?.day_end_hour;
    let today = super::business_date(pos_fiscal::event::now_in_belgium(), day_end_hour);
    let to = NaiveDate::parse_from_str(&today, "%Y-%m-%d").map_err(errors::internal)?;
    let from = to - chrono::Duration::days(WINDOW_DAYS - 1);
    let mut ranking: Vec<(i64, i64)> = units_sold(db, from, to)?
        .into_iter()
        .filter(|(id, milli)| *milli > 0 && *id != GIFT_VOUCHER_ITEM_ID)
        .collect();
    ranking.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    ranking.truncate(CACHED_RANKS);
    Ok(ranking)
}

/// Whether the ranking must be computed again: none yet, a Z made since, a
/// new business day, or an hour later while the tab is not full.
fn is_due(state: &AppState, db: &rusqlite::Connection, cached: usize) -> Result<bool, String> {
    let Some(last) = cache::computed(db).map_err(errors::internal)? else {
        return Ok(true);
    };
    let grows = cached < TOP_SOLD_COUNT && last.age_minutes >= GROW_AFTER_MINUTES;
    if last.z_since || grows {
        return Ok(true);
    }
    let day_end_hour = state.config.lock().map_err(errors::internal)?.day_end_hour;
    let at = chrono::DateTime::parse_from_rfc3339(&last.at)
        .map_err(errors::internal)?
        .with_timezone(&chrono_tz::Europe::Brussels);
    let today = super::business_date(pos_fiscal::event::now_in_belgium(), day_end_hour);
    Ok(super::business_date(at, day_end_hour) != today)
}

/// The ids of `ids` that take the 18 places: each at its own place, and one
/// that is not `shown` replaced there by the next best seller.
fn places(ids: &[i64], shown: impl Fn(i64) -> bool) -> Vec<i64> {
    let (first, rest) = ids.split_at(ids.len().min(TOP_SOLD_COUNT));
    let mut next = rest.iter().copied().filter(|id| shown(*id));
    first
        .iter()
        .filter_map(|id| if shown(*id) { Some(*id) } else { next.next() })
        .collect()
}

/// The fresh ranking (best first) in the order of the tab: a product among
/// the 18 best that already had a place in `before` keeps it, a new one takes
/// the first place that is free. The ranks after the 18 stay as they are.
fn keep_places(before: &[i64], fresh: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    let mut fresh = fresh;
    let rest = fresh.split_off(fresh.len().min(TOP_SOLD_COUNT));
    let kept = |id: &i64| fresh.iter().find(|(f, _)| f == id).copied();
    let mut newcomers = fresh.iter().filter(|(id, _)| !before.contains(id)).copied();
    let mut order: Vec<(i64, i64)> = before
        .iter()
        .filter_map(|id| kept(id).or_else(|| newcomers.next()))
        .collect();
    order.extend(newcomers);
    order.extend(rest);
    order
}

/// The 18 places of the most sold, computed again first when they are due.
fn top_sold(
    state: &AppState,
    db: &rusqlite::Connection,
    shown: impl Fn(i64) -> bool,
) -> Result<Vec<i64>, String> {
    let read = || -> Result<Vec<i64>, String> {
        let ranking = cache::ranking(db).map_err(errors::internal)?;
        Ok(ranking.into_iter().map(|(id, _)| id).collect())
    };
    let cached = read()?;
    if !is_due(state, db, cached.len())? {
        return Ok(places(&cached, shown));
    }
    let mut fresh = compute_ranking(state, db)?;
    fresh.retain(|(id, _)| shown(*id));
    let before = places(&cached, &shown);
    cache::replace(db, &keep_places(&before, fresh)).map_err(errors::internal)?;
    Ok(places(&read()?, shown))
}

/// The products of the "Favoris" tab, in display order. Any logged-in
/// operator. Empty when there is nothing to show (the UIs then hide the tab).
pub fn do_list_favourites(state: &AppState, lang: Option<String>) -> Result<Vec<MenuItem>, String> {
    access::operator(state, Access::Staff)?;
    let lang = lang.as_deref().unwrap_or("fr");
    let db = state.db.lock().map_err(errors::internal)?;
    let settings = owner_settings::get::<FavouritesSettings>(&db, KEY_FAVOURITES)?;
    // The sold-out products whose end of day is past get their `expired` log row now.
    super::sold_out::expire_due(&db);
    // A product of a category that is switched off (or off the grid) is not on any tab, so it is
    // not on this one either: the product query alone does not look at its category.
    let shown: HashSet<i64> = menu_queries::get_categories(&db, lang)
        .map_err(errors::internal)?
        .into_iter()
        .map(|c| c.id)
        .collect();
    let menu = menu_queries::get_menu_items(&db, None, lang).map_err(errors::internal)?;
    let mut by_id: HashMap<i64, MenuItem> = menu
        .into_iter()
        .filter(|m| shown.contains(&m.category_id))
        .map(|m| (m.id, m))
        .collect();
    let items = match settings.mode {
        FavouritesMode::Selection => settings
            .selection
            .iter()
            .filter_map(|id| by_id.remove(id))
            .collect(),
        FavouritesMode::TopSold => {
            let on_sale = |id: i64| by_id.get(&id).is_some_and(|m| m.active);
            top_sold(state, &db, on_sale)?
                .into_iter()
                .filter_map(|id| by_id.remove(&id))
                .collect()
        }
    };
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_the_most_sold_with_no_selection() {
        let defaults = FavouritesSettings::default();
        assert_eq!(defaults.mode, FavouritesMode::TopSold);
        assert_eq!(defaults.selection, Vec::<i64>::new());
    }

    #[test]
    fn the_setting_has_a_stable_json_form() {
        let json = serde_json::to_string(&FavouritesSettings {
            mode: FavouritesMode::Selection,
            selection: vec![3, 1],
        })
        .unwrap();
        assert_eq!(json, r#"{"mode":"selection","selection":[3,1]}"#);
        let back: FavouritesSettings = serde_json::from_str(r#"{"mode":"top_sold"}"#).unwrap();
        assert_eq!(back, FavouritesSettings::default());
    }

    #[test]
    fn a_product_that_stays_keeps_its_place_and_a_new_one_takes_the_free_one() {
        let ids = |order: Vec<(i64, i64)>| order.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        // 2 left, 9 is new: it takes the place of 2 although it sells best.
        let fresh = vec![(9, 50), (3, 40), (1, 30)];
        assert_eq!(ids(keep_places(&[1, 2, 3], fresh)), [1, 9, 3]);
        // More new ones than free places: the others go to the end, best first.
        let fresh = vec![(8, 50), (9, 40), (1, 30)];
        assert_eq!(ids(keep_places(&[1], fresh)), [1, 8, 9]);
        // One left and nobody new: the places after it move up.
        assert_eq!(ids(keep_places(&[1, 2, 3], vec![(3, 2), (1, 1)])), [1, 3]);
        assert_eq!(ids(keep_places(&[], vec![(3, 2), (1, 1)])), [3, 1]);
    }

    #[test]
    fn a_product_off_sale_gives_its_place_to_the_nineteenth() {
        let ids: Vec<i64> = (1..=20).collect();
        let shown = places(&ids, |id| id != 4);
        assert_eq!(shown.len(), TOP_SOLD_COUNT);
        assert_eq!(shown[3], 19);
        assert_eq!(shown[4], 5);
        assert_eq!(places(&[1, 2, 3], |id| id != 2), [1, 3]);
    }
}
