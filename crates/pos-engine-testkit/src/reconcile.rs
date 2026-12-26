//! The books of the till against those of the FDM, at the end of a test.
//!
//! Every event the FDM signed is archived once, with the numbers the FDM
//! gave it, and nothing else is. [`TestApp`] checks it by itself when it is
//! dropped, for every test that signs on a [`super::LossyFdm`]: a double
//! signature or a lost event fails the test, also where the test looks at
//! something else.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

use super::fdm_drop::Journal;
use super::harness::TestApp;

/// One signed event as the FDM numbers it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Signed {
    label: String,
    event_counter: i64,
}

/// What the till signed on, and from where in its archive.
#[derive(Debug, Clone)]
pub struct Books {
    journal: Journal,
    /// The last event archived before this FDM.
    after_event: i64,
}

fn signed(fdm_ref: &Value) -> Option<(i64, Signed)> {
    Some((
        fdm_ref["totalCounter"].as_i64()?,
        Signed {
            label: fdm_ref["eventLabel"].as_str()?.to_string(),
            event_counter: fdm_ref["eventCounter"].as_i64()?,
        },
    ))
}

impl TestApp {
    pub(crate) fn reconcile_with(&self, journal: Journal) {
        // The same FDM set again: the books go on.
        if let Some(books) = &*self.books.lock().unwrap()
            && Arc::ptr_eq(&books.journal, &journal)
        {
            return;
        }
        let after_event = self.fiscal_events().last().map_or(0, |e| e.id);
        *self.books.lock().unwrap() = Some(Books {
            journal,
            after_event,
        });
    }

    /// The test makes the books differ on purpose: do not compare them.
    pub fn without_reconciliation(&self) {
        *self.books.lock().unwrap() = None;
    }

    /// Compare the archive with what the FDM signed: what differs, or
    /// nothing. Without a [`super::LossyFdm`] there is nothing to compare.
    pub fn reconcile(&self) -> Result<(), String> {
        let Some(books) = self.books.lock().unwrap().clone() else {
            return Ok(());
        };
        // By total counter: an answer given again carries the same one.
        let mut on_fdm = BTreeMap::new();
        for sent in Arc::clone(&books.journal).lock().unwrap().iter() {
            let data = sent.answer.iter().filter_map(|a| a["data"].as_object());
            for answer in data.flat_map(|d| d.values()) {
                if let Some((total, event)) = signed(&answer["fdmRef"]) {
                    let known = on_fdm.insert(total, event.clone());
                    if known.is_some_and(|k| k != event) {
                        return Err(format!("the FDM used total counter {total} twice"));
                    }
                }
            }
        }

        let archived: Vec<_> = self
            .fiscal_events()
            .into_iter()
            .filter(|e| e.id > books.after_event)
            .collect();
        let mut in_archive = BTreeMap::new();
        for event in &archived {
            let answer: Value =
                serde_json::from_str(event.fdm_response_json.as_deref().unwrap_or("null"))
                    .map_err(|e| e.to_string())?;
            let Some((total, signed)) = signed(&answer["fdmRef"]) else {
                return Err(format!("event {} is archived unsigned", event.id));
            };
            if in_archive.insert(total, signed).is_some() {
                return Err(format!("signature {total} is archived twice"));
            }
        }
        if let Some((total, event)) = in_archive.iter().find(|(t, e)| on_fdm.get(t) != Some(e)) {
            return Err(format!("archived, not signed: {total} {event:?}"));
        }
        // A request still open may be signed: the till will ask again.
        let open = self
            .open_pending()
            .map_or(0, |p| usize::try_from(p.ticket_count).unwrap_or(0));
        let missing: Vec<_> = on_fdm
            .iter()
            .filter(|(total, _)| !in_archive.contains_key(total))
            .collect();
        if missing.len() > open {
            return Err(format!(
                "signed, not archived ({open} still awaited): {missing:?}"
            ));
        }

        // The ticket numbers of each label follow each other.
        let mut last: BTreeMap<&str, i64> = BTreeMap::new();
        for event in &archived {
            let number = event.sequence_number;
            if let Some(before) = last.insert(&event.event_type, number)
                && number != before + 1
            {
                let label = &event.event_type;
                return Err(format!("{label}: ticket {number} follows {before}"));
            }
        }
        Ok(())
    }
}

impl Drop for TestApp {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        if let Err(difference) = self.reconcile() {
            panic!("the till and the FDM disagree: {difference}");
        }
    }
}
