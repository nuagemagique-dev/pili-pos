//! The times staff may give an online order, by where it comes from.
//!
//! A platform only takes what its rules allow (pages of the order hub's
//! bridges, read 2026-12-26), so the screens offer nothing else:
//!
//! | Order                       | Answer within | Another time when accepting | Delay once accepted        |
//! |-----------------------------|---------------|-----------------------------|----------------------------|
//! | Webshop                     | no limit      | yes                         | yes, until it is ready     |
//! | Uber Eats                   | 10 min        | yes                         | no                         |
//! | Deliveroo                   | 3 min         | up to 10 min later          | up to 10 min later in all, before the kitchen starts |
//! | Takeaway.com (Just Eat)     | 5 min         | when the restaurant delivers | no                        |
//! | Another platform            | not known     | no                          | no                         |
//!
//! Deliveroo rounds a delay to an even number of minutes, hence 4, 6, 10.

use chrono::{DateTime, Duration, FixedOffset, Utc};
use serde::Serialize;

/// The most Deliveroo lets a restaurant move an order.
const DELIVEROO_MAX_DELAY: i64 = 10;

/// The minutes a source without a limit of its own may add to the time an
/// order already has.
const LATER: [i64; 7] = [0, 10, 20, 30, 40, 50, 60];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    Webshop,
    UberEats,
    Deliveroo,
    JustEat,
    OtherPlatform,
}

/// From when the minutes of [`AcceptChoices`] count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AcceptFrom {
    /// Now: "Prêt dans 40 min".
    Now,
    /// The time the order already has: 0 keeps it.
    Promised,
}

/// The times offered beside "Accepter".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AcceptChoices {
    pub from: AcceptFrom,
    pub minutes: Vec<i64>,
    /// The one "Accepter" sends when nobody chooses.
    pub proposed: i64,
}

/// What the rules look at.
#[derive(Debug, Clone, Copy, Default)]
pub struct OnlineOrder<'a> {
    pub source: &'a str,
    /// `platform` or `webshop`.
    pub channel_kind: Option<&'a str>,
    pub status: &'a str,
    /// The customer wants it as soon as possible: a time it carries is an
    /// estimate, not a wish.
    pub asap: bool,
    /// The restaurant's own driver takes it.
    pub restaurant_delivers: bool,
    /// When the customer ordered (RFC 3339).
    pub ordered_at: Option<&'a str>,
    /// The time the platform or the customer set first (RFC 3339).
    pub expected_time: Option<&'a str>,
    /// The time promised so far (RFC 3339), else the expected one.
    pub promised_time: Option<&'a str>,
}

impl OnlineOrder<'_> {
    fn origin(&self) -> Origin {
        if self.channel_kind != Some("platform") {
            return Origin::Webshop;
        }
        let source = self.source.to_lowercase();
        if source.contains("deliveroo") {
            Origin::Deliveroo
        } else if source.contains("uber") {
            Origin::UberEats
        } else if source.contains("takeaway") || source.contains("just eat") {
            Origin::JustEat
        } else {
            Origin::OtherPlatform
        }
    }

    /// Not answered yet.
    fn is_new(&self) -> bool {
        matches!(self.status, "new" | "received")
    }

    /// When the platform gives up on the order if nobody answers.
    pub fn answer_by(&self) -> Option<String> {
        if !self.is_new() {
            return None;
        }
        let minutes = match self.origin() {
            Origin::Deliveroo => 3,
            Origin::JustEat => 5,
            Origin::UberEats => 10,
            Origin::Webshop | Origin::OtherPlatform => return None,
        };
        let ordered = parse(self.ordered_at?)?;
        Some((ordered + Duration::minutes(minutes)).to_rfc3339())
    }

    /// The times to choose from before accepting; `None` when the source
    /// takes no other time than its own.
    pub fn accept_choices(&self) -> Option<AcceptChoices> {
        if !self.is_new() {
            return None;
        }
        // Only the restaurant answers for its own webshop: an estimate
        // does not hold it, the kitchen says how long it needs.
        let estimate = self.asap && self.origin() == Origin::Webshop;
        let promised = !estimate && self.promised_time.and_then(parse).is_some();
        let later = match self.origin() {
            Origin::Webshop | Origin::UberEats => LATER.to_vec(),
            Origin::JustEat if self.restaurant_delivers => LATER.to_vec(),
            Origin::Deliveroo if promised => vec![0, 4, 6, 10],
            Origin::Deliveroo | Origin::JustEat | Origin::OtherPlatform => return None,
        };
        if promised {
            return Some(AcceptChoices {
                from: AcceptFrom::Promised,
                minutes: later,
                proposed: 0,
            });
        }
        // The restaurant's own driver needs the time to get there.
        let (range, proposed) = if self.restaurant_delivers {
            (30..=90, 40)
        } else {
            (20..=60, 30)
        };
        Some(AcceptChoices {
            from: AcceptFrom::Now,
            minutes: range.step_by(10).collect(),
            proposed,
        })
    }

    /// The minutes "Retarder" may add now; empty when the source no longer
    /// hears of another time.
    pub fn delay_choices(&self, now: DateTime<Utc>) -> Vec<i64> {
        match (self.origin(), self.status) {
            (Origin::Webshop, "accepted" | "in_preparation") => vec![15, 30, 45],
            (Origin::Deliveroo, "accepted") => {
                let Some(expected) = self.expected_time.and_then(parse) else {
                    return Vec::new();
                };
                let latest = expected + Duration::minutes(DELIVEROO_MAX_DELAY);
                // The screens add the minutes to the promised time, or to
                // now once that is past.
                let from = self
                    .promised_time
                    .and_then(parse)
                    .map_or(now, |t| t.to_utc().max(now));
                [4, 6, 10]
                    .into_iter()
                    .filter(|m| from + Duration::minutes(*m) <= latest)
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

fn parse(time: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(time).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn platform(source: &str) -> OnlineOrder<'_> {
        OnlineOrder {
            source,
            channel_kind: Some("platform"),
            status: "new",
            ordered_at: Some("2026-12-26T19:00:00+01:00"),
            expected_time: Some("2026-12-26T19:30:00+01:00"),
            promised_time: Some("2026-12-26T19:30:00+01:00"),
            ..OnlineOrder::default()
        }
    }

    fn webshop(service_type: &str) -> OnlineOrder<'_> {
        OnlineOrder {
            source: "Webshop",
            channel_kind: Some("webshop"),
            status: "received",
            restaurant_delivers: service_type == "delivery",
            ordered_at: Some("2026-12-26T19:00:00+01:00"),
            ..OnlineOrder::default()
        }
    }

    fn at(time: &str) -> DateTime<Utc> {
        parse(time).unwrap().to_utc()
    }

    #[test]
    fn each_platform_has_its_own_deadline() {
        for (source, deadline) in [
            ("Deliveroo", Some("2026-12-26T19:03:00+01:00")),
            ("Takeaway.com", Some("2026-12-26T19:05:00+01:00")),
            ("Just Eat Takeaway", Some("2026-12-26T19:05:00+01:00")),
            ("Uber Eats", Some("2026-12-26T19:10:00+01:00")),
            ("Other", None),
        ] {
            assert_eq!(
                platform(source).answer_by().as_deref(),
                deadline,
                "{source}"
            );
        }
        assert_eq!(webshop("delivery").answer_by(), None);
        // Answered: nothing left to count down.
        let accepted = OnlineOrder {
            status: "accepted",
            ..platform("Deliveroo")
        };
        assert_eq!(accepted.answer_by(), None);
    }

    #[test]
    fn a_webshop_order_offers_the_minutes_of_the_kitchen() {
        let delivery = webshop("delivery").accept_choices().unwrap();
        assert_eq!(delivery.from, AcceptFrom::Now);
        assert_eq!(delivery.minutes, [30, 40, 50, 60, 70, 80, 90]);
        assert_eq!(delivery.proposed, 40);
        let collection = webshop("collection").accept_choices().unwrap();
        assert_eq!(collection.minutes, [20, 30, 40, 50, 60]);
        assert_eq!(collection.proposed, 30);
    }

    #[test]
    fn an_order_with_its_own_time_keeps_it_or_moves_it() {
        let planned = OnlineOrder {
            promised_time: Some("2026-12-26T20:00:00+01:00"),
            ..webshop("collection")
        };
        for order in [planned, platform("Uber Eats")] {
            let choices = order.accept_choices().unwrap();
            assert_eq!(choices.from, AcceptFrom::Promised);
            assert_eq!(choices.minutes, [0, 10, 20, 30, 40, 50, 60]);
            assert_eq!(choices.proposed, 0);
        }
        let deliveroo = platform("Deliveroo").accept_choices().unwrap();
        assert_eq!(deliveroo.minutes, [0, 4, 6, 10]);
    }

    #[test]
    fn an_estimate_holds_a_platform_order_but_not_the_webshop() {
        let estimated = |order| OnlineOrder {
            asap: true,
            promised_time: Some("2026-12-26T19:30:00+01:00"),
            ..order
        };
        let own = estimated(webshop("delivery")).accept_choices().unwrap();
        assert_eq!(own.from, AcceptFrom::Now);
        assert_eq!(own.minutes, [30, 40, 50, 60, 70, 80, 90]);
        assert_eq!(own.proposed, 40);
        // The platform told its customer and its rider that time.
        let uber = estimated(platform("Uber Eats")).accept_choices().unwrap();
        assert_eq!(uber.from, AcceptFrom::Promised);
        assert_eq!(uber.proposed, 0);
        let deliveroo = estimated(platform("Deliveroo")).accept_choices().unwrap();
        assert_eq!(deliveroo.minutes, [0, 4, 6, 10]);
    }

    #[test]
    fn takeaway_takes_another_time_only_when_the_restaurant_delivers() {
        assert_eq!(platform("Takeaway.com").accept_choices(), None);
        let own = OnlineOrder {
            restaurant_delivers: true,
            ..platform("Takeaway.com")
        };
        assert_eq!(own.accept_choices().unwrap().minutes, LATER);
        assert_eq!(platform("Other").accept_choices(), None);
    }

    #[test]
    fn deliveroo_never_moves_more_than_ten_minutes_in_all() {
        let accepted = OnlineOrder {
            status: "accepted",
            ..platform("Deliveroo")
        };
        let early = at("2026-12-26T19:05:00+01:00");
        assert_eq!(accepted.delay_choices(early), [4, 6, 10]);
        // Six minutes given already: four are left.
        let moved = OnlineOrder {
            promised_time: Some("2026-12-26T19:36:00+01:00"),
            ..accepted
        };
        assert_eq!(moved.delay_choices(early), [4]);
        // The promised time is past: the minutes count from now.
        assert_eq!(
            accepted.delay_choices(at("2026-12-26T19:34:00+01:00")),
            [4, 6]
        );
        assert_eq!(
            accepted.delay_choices(at("2026-12-26T19:45:00+01:00")),
            Vec::<i64>::new()
        );
        // The kitchen started: Deliveroo takes no more.
        let cooking = OnlineOrder {
            status: "in_preparation",
            ..accepted
        };
        assert_eq!(cooking.delay_choices(early), Vec::<i64>::new());
    }

    #[test]
    fn only_the_webshop_and_deliveroo_hear_of_a_delay() {
        let now = at("2026-12-26T19:05:00+01:00");
        for status in ["accepted", "in_preparation"] {
            let order = OnlineOrder {
                status,
                ..webshop("delivery")
            };
            assert_eq!(order.delay_choices(now), [15, 30, 45]);
            for source in ["Uber Eats", "Takeaway.com", "Other"] {
                let order = OnlineOrder {
                    status,
                    ..platform(source)
                };
                assert!(order.delay_choices(now).is_empty(), "{source}");
            }
        }
        assert_eq!(webshop("delivery").delay_choices(now), Vec::<i64>::new());
    }
}
