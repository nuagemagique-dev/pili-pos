//! The state machine of one charge: every state × every event, and a search
//! of every path.

use std::collections::{BTreeSet, VecDeque};

use pos_softpos::{Approval, CardType, ChargeState, Event, Final, Outcome, next};
use proptest::prelude::*;

fn approval() -> Approval {
    Approval {
        amount_cents: 1022,
        card_type: CardType::Debit,
        brand: Some("Bancontact".into()),
        provider_reference: Some("P-1".into()),
        authorisation_code: Some("00 123456".into()),
        masked_pan: Some("1234".into()),
    }
}

fn unknown() -> Final {
    Final::Unknown { detail: "u".into() }
}

fn finals() -> Vec<Final> {
    vec![
        Final::Approved(approval()),
        Final::Declined { reason: "d".into() },
        Final::Cancelled,
        Final::NotSent { detail: "n".into() },
        unknown(),
    ]
}

fn states() -> Vec<ChargeState> {
    let mut all = vec![
        ChargeState::Requested,
        ChargeState::Ready,
        ChargeState::Launched,
        ChargeState::Recovering { tries: 0 },
        ChargeState::Recovering { tries: 1 },
        ChargeState::Recovering { tries: 2 },
        ChargeState::Recovering { tries: u32::MAX },
        ChargeState::Signed,
    ];
    all.extend(finals().into_iter().map(ChargeState::Resolved));
    all.extend(finals().into_iter().map(ChargeState::Reported));
    all
}

fn outcomes() -> Vec<Outcome> {
    vec![
        Outcome::Approved(approval()),
        Outcome::Declined { reason: "d".into() },
        Outcome::Cancelled,
        Outcome::Unknown { detail: "u".into() },
    ]
}

fn events() -> Vec<Event> {
    let mut all = vec![
        Event::IntentAccepted,
        Event::IntentRefused {
            code: "amount_changed".into(),
        },
        Event::GaveUp,
        Event::Launching,
        Event::NoAnswer,
        Event::RecoveryStarted,
        Event::Acknowledged,
        Event::SaleSigned,
        Event::Restarted,
    ];
    all.extend(outcomes().into_iter().map(Event::Answer));
    all.extend(outcomes().into_iter().map(Event::RecoveryAnswer));
    all
}

/// A short label: the variant, and for finals which one.
fn state_label(state: &ChargeState) -> String {
    let known = |f: &Final| match f {
        Final::Approved(_) => "approved",
        Final::Declined { .. } => "declined",
        Final::Cancelled => "cancelled",
        Final::NotSent { .. } => "not_sent",
        Final::Unknown { .. } => "unknown",
    };
    match state {
        ChargeState::Requested => "requested".into(),
        ChargeState::Ready => "ready".into(),
        ChargeState::Launched => "launched".into(),
        ChargeState::Recovering { tries } if *tries > 2 => "recovering:max".into(),
        ChargeState::Recovering { tries } => format!("recovering:{tries}"),
        ChargeState::Resolved(f) => format!("resolved:{}", known(f)),
        ChargeState::Reported(f) => format!("reported:{}", known(f)),
        ChargeState::Signed => "signed".into(),
    }
}

fn event_label(event: &Event) -> String {
    let what = |o: &Outcome| match o {
        Outcome::Approved(_) => "approved",
        Outcome::Declined { .. } => "declined",
        Outcome::Cancelled => "cancelled",
        Outcome::Unknown { .. } => "unknown",
    };
    match event {
        Event::IntentAccepted => "accepted".into(),
        Event::IntentRefused { .. } => "refused".into(),
        Event::GaveUp => "gave_up".into(),
        Event::Launching => "launching".into(),
        Event::Answer(o) => format!("answer:{}", what(o)),
        Event::NoAnswer => "no_answer".into(),
        Event::RecoveryStarted => "recovery".into(),
        Event::RecoveryAnswer(o) => format!("recovered:{}", what(o)),
        Event::Acknowledged => "ack".into(),
        Event::SaleSigned => "sale".into(),
        Event::Restarted => "restart".into(),
    }
}

/// Every allowed transition. A pair that is not here must be refused.
const ALLOWED: &[(&str, &[(&str, &str)])] = &[
    (
        "requested",
        &[
            ("accepted", "ready"),
            ("refused", "resolved:not_sent"),
            ("gave_up", "resolved:not_sent"),
            ("restart", "resolved:not_sent"),
        ],
    ),
    (
        "ready",
        &[
            ("launching", "launched"),
            ("refused", "resolved:not_sent"),
            ("gave_up", "resolved:not_sent"),
            ("restart", "resolved:not_sent"),
        ],
    ),
    (
        "launched",
        &[
            ("answer:approved", "resolved:approved"),
            ("answer:declined", "resolved:declined"),
            ("answer:cancelled", "resolved:cancelled"),
            ("answer:unknown", "recovering:0"),
            ("no_answer", "recovering:0"),
            ("restart", "recovering:0"),
        ],
    ),
    (
        "recovering:0",
        &[
            ("recovery", "recovering:0"),
            ("restart", "recovering:0"),
            ("recovered:approved", "resolved:approved"),
            ("recovered:declined", "resolved:declined"),
            ("recovered:cancelled", "resolved:cancelled"),
            ("recovered:unknown", "recovering:1"),
            ("no_answer", "recovering:1"),
            ("answer:approved", "resolved:approved"),
            ("answer:declined", "resolved:declined"),
            ("answer:cancelled", "resolved:cancelled"),
            ("answer:unknown", "recovering:0"),
        ],
    ),
    (
        "recovering:1",
        &[
            ("recovery", "recovering:1"),
            ("restart", "recovering:1"),
            ("recovered:approved", "resolved:approved"),
            ("recovered:declined", "resolved:declined"),
            ("recovered:cancelled", "resolved:cancelled"),
            ("recovered:unknown", "recovering:2"),
            ("no_answer", "recovering:2"),
            ("answer:approved", "resolved:approved"),
            ("answer:declined", "resolved:declined"),
            ("answer:cancelled", "resolved:cancelled"),
            ("answer:unknown", "recovering:1"),
        ],
    ),
    (
        "recovering:2",
        &[
            ("recovery", "recovering:2"),
            ("restart", "recovering:2"),
            ("recovered:approved", "resolved:approved"),
            ("recovered:declined", "resolved:declined"),
            ("recovered:cancelled", "resolved:cancelled"),
            ("recovered:unknown", "resolved:unknown"),
            ("no_answer", "resolved:unknown"),
            ("answer:approved", "resolved:approved"),
            ("answer:declined", "resolved:declined"),
            ("answer:cancelled", "resolved:cancelled"),
            ("answer:unknown", "recovering:2"),
        ],
    ),
    // Cannot be written by `next`; read back from a damaged row it must
    // neither overflow nor try for ever.
    (
        "recovering:max",
        &[
            ("recovery", "recovering:max"),
            ("restart", "recovering:max"),
            ("recovered:approved", "resolved:approved"),
            ("recovered:declined", "resolved:declined"),
            ("recovered:cancelled", "resolved:cancelled"),
            ("recovered:unknown", "resolved:unknown"),
            ("no_answer", "resolved:unknown"),
            ("answer:approved", "resolved:approved"),
            ("answer:declined", "resolved:declined"),
            ("answer:cancelled", "resolved:cancelled"),
            ("answer:unknown", "recovering:max"),
        ],
    ),
    (
        "resolved:approved",
        &[
            ("ack", "reported:approved"),
            ("sale", "signed"),
            ("restart", "resolved:approved"),
        ],
    ),
    (
        "resolved:declined",
        &[
            ("ack", "reported:declined"),
            ("restart", "resolved:declined"),
        ],
    ),
    (
        "resolved:cancelled",
        &[
            ("ack", "reported:cancelled"),
            ("restart", "resolved:cancelled"),
        ],
    ),
    (
        "resolved:not_sent",
        &[
            ("ack", "reported:not_sent"),
            ("restart", "resolved:not_sent"),
        ],
    ),
    (
        "resolved:unknown",
        &[
            ("ack", "reported:unknown"),
            ("sale", "signed"),
            ("restart", "resolved:unknown"),
            ("recovery", "resolved:unknown"),
            ("no_answer", "resolved:unknown"),
            ("recovered:approved", "resolved:approved"),
            ("recovered:declined", "resolved:declined"),
            ("recovered:cancelled", "resolved:cancelled"),
            ("recovered:unknown", "resolved:unknown"),
            ("answer:approved", "resolved:approved"),
            ("answer:declined", "resolved:declined"),
            ("answer:cancelled", "resolved:cancelled"),
            ("answer:unknown", "resolved:unknown"),
        ],
    ),
    (
        "reported:approved",
        &[
            ("ack", "reported:approved"),
            ("sale", "signed"),
            ("restart", "reported:approved"),
        ],
    ),
    (
        "reported:declined",
        &[
            ("ack", "reported:declined"),
            ("restart", "reported:declined"),
        ],
    ),
    (
        "reported:cancelled",
        &[
            ("ack", "reported:cancelled"),
            ("restart", "reported:cancelled"),
        ],
    ),
    (
        "reported:not_sent",
        &[
            ("ack", "reported:not_sent"),
            ("restart", "reported:not_sent"),
        ],
    ),
    (
        "reported:unknown",
        &[
            ("ack", "reported:unknown"),
            ("sale", "signed"),
            ("restart", "reported:unknown"),
            ("recovery", "reported:unknown"),
            ("no_answer", "reported:unknown"),
            ("recovered:approved", "resolved:approved"),
            ("recovered:declined", "resolved:declined"),
            ("recovered:cancelled", "resolved:cancelled"),
            ("recovered:unknown", "reported:unknown"),
            ("answer:approved", "resolved:approved"),
            ("answer:declined", "resolved:declined"),
            ("answer:cancelled", "resolved:cancelled"),
            ("answer:unknown", "reported:unknown"),
        ],
    ),
    (
        "signed",
        &[("ack", "signed"), ("sale", "signed"), ("restart", "signed")],
    ),
];

#[test]
fn every_state_with_every_event() {
    let mut used = 0;
    for state in states() {
        let from = state_label(&state);
        let row = ALLOWED
            .iter()
            .find(|(name, _)| *name == from)
            .unwrap_or_else(|| panic!("no row for {from}"))
            .1;
        for event in events() {
            let on = event_label(&event);
            let expected = row.iter().find(|(name, _)| *name == on).map(|(_, to)| *to);
            let got = next(&state, event).ok().map(|s| state_label(&s));
            assert_eq!(got.as_deref(), expected, "{from} + {on}");
            used += usize::from(expected.is_some());
        }
    }
    // Nothing in the table is misspelt or unused.
    assert_eq!(
        used,
        ALLOWED.iter().map(|(_, row)| row.len()).sum::<usize>()
    );
    assert_eq!(states().len(), ALLOWED.len());
}

#[test]
fn the_payment_data_is_carried_unchanged() {
    let approved = Final::Approved(approval());
    let resolved = next(
        &ChargeState::Launched,
        Event::Answer(Outcome::Approved(approval())),
    )
    .unwrap();
    assert_eq!(resolved, ChargeState::Resolved(approved.clone()));
    let reported = next(&resolved, Event::Acknowledged).unwrap();
    assert_eq!(reported, ChargeState::Reported(approved));
}

#[test]
fn a_refused_intent_keeps_the_code_of_the_till() {
    let state = next(
        &ChargeState::Requested,
        Event::IntentRefused {
            code: "amount_changed".into(),
        },
    )
    .unwrap();
    assert_eq!(
        state,
        ChargeState::Resolved(Final::NotSent {
            detail: "amount_changed".into()
        })
    );
}

/// Every reachable (state, launches so far, launched) of one payment. The
/// space is finite, so this covers paths of any length.
#[test]
fn no_path_launches_twice_or_turns_a_launch_into_not_sent() {
    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::from([(ChargeState::Requested, 0u32)]);
    let mut reached = BTreeSet::new();
    while let Some((state, launches)) = queue.pop_front() {
        if !seen.insert((format!("{state:?}"), launches)) {
            continue;
        }
        reached.insert(state_label(&state));
        assert!(launches <= 1, "two launches reached {state:?}");
        if launches > 0 {
            assert!(
                !matches!(
                    state,
                    ChargeState::Requested
                        | ChargeState::Ready
                        | ChargeState::Resolved(Final::NotSent { .. })
                        | ChargeState::Reported(Final::NotSent { .. })
                ),
                "a launched charge became {state:?}"
            );
        } else {
            assert!(
                matches!(
                    state,
                    ChargeState::Requested
                        | ChargeState::Ready
                        | ChargeState::Resolved(Final::NotSent { .. })
                        | ChargeState::Reported(Final::NotSent { .. })
                ),
                "{state:?} without a launch"
            );
        }
        for event in events() {
            let launching = u32::from(event == Event::Launching);
            if let Ok(after) = next(&state, event) {
                queue.push_back((after, launches + launching));
            }
        }
    }
    // The search visited everything but the damaged row.
    assert_eq!(reached.len(), ALLOWED.len() - 1, "{reached:?}");
}

/// Once known, a result never changes into another one.
#[test]
fn a_known_result_is_never_replaced() {
    for known in finals().into_iter().filter(|f| *f != unknown()) {
        for state in [
            ChargeState::Resolved(known.clone()),
            ChargeState::Reported(known.clone()),
        ] {
            for event in events() {
                match next(&state, event) {
                    Ok(ChargeState::Resolved(f) | ChargeState::Reported(f)) => {
                        assert_eq!(f, known);
                    }
                    Ok(ChargeState::Signed) => assert!(matches!(known, Final::Approved(_))),
                    Ok(other) => panic!("{state:?} went to {other:?}"),
                    Err(_) => {}
                }
            }
        }
    }
}

#[test]
fn every_state_survives_storage() {
    for state in states() {
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(serde_json::from_str::<ChargeState>(&json).unwrap(), state);
    }
}

#[test]
fn a_refusal_names_no_payment_data() {
    let error = next(
        &ChargeState::Requested,
        Event::Answer(Outcome::Approved(approval())),
    )
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "answer is not possible in the state requested"
    );
}

proptest! {
    /// The same two properties on long random histories, refused events included.
    #[test]
    fn random_histories_launch_at_most_once(
        picks in proptest::collection::vec(0usize..17, 0..80)
    ) {
        let all = events();
        prop_assert_eq!(all.len(), 17);
        let mut state = ChargeState::Requested;
        let mut launches = 0;
        for pick in picks {
            let event = all[pick].clone();
            let launching = event == Event::Launching;
            if let Ok(after) = next(&state, event) {
                launches += u32::from(launching);
                state = after;
            }
            prop_assert!(launches <= 1);
            if launches == 1 {
                let not_sent = matches!(
                    state,
                    ChargeState::Resolved(Final::NotSent { .. })
                        | ChargeState::Reported(Final::NotSent { .. })
                );
                prop_assert!(!not_sent);
            }
        }
    }
}
