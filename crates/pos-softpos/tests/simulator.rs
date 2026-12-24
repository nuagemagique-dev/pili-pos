//! The simulated provider, with and without its feature.

#[cfg(not(feature = "simulator"))]
#[test]
fn a_shipped_build_has_no_simulator() {
    use pos_softpos::{ProviderKind, SoftPosError, provider};
    for accept_unvalidated in [false, true] {
        assert_eq!(
            provider(ProviderKind::Simulator, accept_unvalidated).unwrap_err(),
            SoftPosError::NotInThisBuild
        );
    }
}

#[cfg(feature = "simulator")]
mod simulated {
    use std::collections::BTreeMap;

    use pos_softpos::{
        AppResponse, CardType, ChargeRequest, Outcome, ProviderKind, SoftPosProvider, provider,
    };

    fn simulator() -> Box<dyn SoftPosProvider> {
        provider(ProviderKind::Simulator, false).expect("in this build")
    }

    fn request() -> ChargeRequest {
        ChargeRequest {
            reference: "R-1".into(),
            amount_cents: 1022,
            language: "fr".into(),
        }
    }

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn read(pairs: &[(&str, &str)]) -> Outcome {
        let response = AppResponse {
            extras: Some(map(pairs)),
        };
        let charge = simulator().read_charge(&request(), &response);
        assert_eq!(charge, simulator().read_recovery(&request(), &response));
        charge
    }

    #[test]
    fn golden_launches() {
        let charge = simulator().charge(&request(), "S-1").unwrap();
        assert_eq!(
            charge.action,
            "dev.nuagemagique.pilipos.waiter.SIMULATE_PAYMENT"
        );
        assert_eq!(charge.package, None);
        assert_eq!(
            charge.extras,
            map(&[
                ("SIM_SESSION", "S-1"),
                ("SIM_KIND", "charge"),
                ("SIM_REFERENCE", "R-1"),
                ("SIM_AMOUNT", "1022"),
            ])
        );
        let recover = simulator().recover("S-1").unwrap();
        assert_eq!(
            recover.extras,
            map(&[("SIM_SESSION", "S-1"), ("SIM_KIND", "recover")])
        );
        assert_eq!(simulator().kind(), ProviderKind::Simulator);
    }

    #[test]
    fn an_invalid_request_launches_nothing() {
        let zero = ChargeRequest {
            amount_cents: 0,
            ..request()
        };
        assert!(simulator().charge(&zero, "S-1").is_err());
        assert!(simulator().charge(&request(), "").is_err());
        assert!(simulator().recover("").is_err());
    }

    #[test]
    fn each_result() {
        let reply = |result| {
            read(&[
                ("SIM_RESULT", result),
                ("SIM_REFERENCE", "R-1"),
                ("SIM_AMOUNT", "1022"),
                ("SIM_BRAND", "bancontact"),
            ])
        };
        match reply("approved") {
            Outcome::Approved(a) => {
                assert_eq!(a.amount_cents, 1022);
                assert_eq!(a.brand.as_deref(), Some("Bancontact"));
                assert_eq!(a.card_type, CardType::Debit);
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(reply("declined"), Outcome::Declined { .. }));
        assert_eq!(reply("cancelled"), Outcome::Cancelled);
        for result in ["unknown", "", "APPROVED"] {
            assert!(matches!(reply(result), Outcome::Unknown { .. }));
        }
    }

    #[test]
    fn an_answer_that_does_not_match_is_unknown() {
        let unknown = |pairs: &[(&str, &str)]| {
            let outcome = read(pairs);
            assert!(
                matches!(outcome, Outcome::Unknown { .. }),
                "{pairs:?}: {outcome:?}"
            );
        };
        unknown(&[]);
        unknown(&[("SIM_RESULT", "approved"), ("SIM_AMOUNT", "1022")]);
        unknown(&[("SIM_RESULT", "declined"), ("SIM_REFERENCE", "R-2")]);
        unknown(&[("SIM_RESULT", "approved"), ("SIM_REFERENCE", "R-1")]);
        unknown(&[
            ("SIM_RESULT", "approved"),
            ("SIM_REFERENCE", "R-1"),
            ("SIM_AMOUNT", "1021"),
        ]);
        let nothing = AppResponse { extras: None };
        assert!(matches!(
            simulator().read_charge(&request(), &nothing),
            Outcome::Unknown { .. }
        ));
    }
}
