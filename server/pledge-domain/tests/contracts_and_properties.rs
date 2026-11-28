use std::time::Duration;

use chrono::{TimeDelta, Utc};
use pledge_domain::{
    Adjustment, AdjustmentChoice, ClarificationRound, Command, CommitmentError, CommitmentId,
    CommitmentRecord, CommitmentWindow, CounterpartyName, DialogContext, EndpointUrl, Forecast,
    ForecastError, HistoryLimit, HttpStatusCode, Likelihood, ModelName, OutcomeNote, OutcomeStatus,
    OwnerName, PhoneNumber, PrimitiveError, ProposalText, ProviderMessageId, RequestTimeout,
    RiskDriver, RiskList, SamplingTemperature, SmsBody, SmsSender, build_model_input,
};
use proptest::prelude::*;

// ---------------------------------------------------------------------------
// Negative & boundary contract tests
// ---------------------------------------------------------------------------

#[test]
fn rejects_invalid_phone_numbers() {
    for bad in [
        "",
        "   ",
        "123",
        "123456",
        "1234567890123456",
        "abc-def-ghij",
    ] {
        assert!(
            matches!(
                PhoneNumber::parse(bad),
                Err(CommitmentError::InvalidPhoneNumber(_))
            ),
            "expected InvalidPhoneNumber for {bad:?}"
        );
    }
}

#[test]
fn sms_sender_accepts_phone_and_alphanumeric_and_rejects_invalid() {
    assert_eq!(
        SmsSender::parse("+46 70-123 45 67").unwrap().as_str(),
        "46701234567"
    );
    assert_eq!(
        SmsSender::parse("Vonage APIs").unwrap().as_str(),
        "Vonage APIs"
    );
    assert_eq!(SmsSender::parse("Pledge").unwrap().as_str(), "Pledge");

    for bad in ["", "   ", "123", "WayTooLongSenderID", "Bad!Sender"] {
        assert!(
            matches!(
                SmsSender::parse(bad),
                Err(CommitmentError::InvalidSmsSender(_))
            ),
            "expected InvalidSmsSender for {bad:?}"
        );
    }
}

#[test]
fn rejects_invalid_commitment_ids() {
    for bad in ["", "   ", "#", "C-", "C-12 34", "C-ab!2"] {
        assert!(
            matches!(
                CommitmentId::parse(bad),
                Err(CommitmentError::InvalidCommitmentId(_))
            ),
            "expected InvalidCommitmentId for {bad:?}"
        );
    }
}

#[test]
fn rejects_inverted_commitment_window() {
    let now = Utc::now();
    let earlier = now - TimeDelta::seconds(1);
    assert!(matches!(
        CommitmentWindow::new(now, earlier),
        Err(CommitmentError::InvertedWindow { .. })
    ));
}

#[test]
fn rejects_empty_and_oversized_semantic_texts() {
    assert!(matches!(
        ProposalText::parse("   \n\t "),
        Err(PrimitiveError::Empty { field: "proposal" })
    ));
    let huge = "a".repeat(2_001);
    assert!(matches!(
        ProposalText::parse(&huge),
        Err(PrimitiveError::TooLong {
            field: "proposal",
            ..
        })
    ));
    assert!(matches!(
        OutcomeNote::parse(""),
        Err(PrimitiveError::Empty {
            field: "outcome_note"
        })
    ));
    assert!(matches!(
        SmsBody::parse("  "),
        Err(PrimitiveError::Empty { field: "sms_body" })
    ));
    assert!(matches!(
        ModelName::parse(""),
        Err(PrimitiveError::Empty {
            field: "model_name"
        })
    ));
    assert!(matches!(
        ProviderMessageId::parse("\t"),
        Err(PrimitiveError::Empty {
            field: "provider_message_id"
        })
    ));
}

#[test]
fn rejects_invalid_endpoint_urls() {
    for bad in [
        "",
        "ftp://example.com",
        "http://",
        "https://bad host/v1",
        "localhost:8080",
    ] {
        assert!(
            matches!(
                EndpointUrl::parse(bad),
                Err(PrimitiveError::InvalidEndpointUrl(_))
            ),
            "expected InvalidEndpointUrl for {bad:?}"
        );
    }
}

#[test]
fn rejects_out_of_range_semantic_numbers() {
    assert!(matches!(
        HistoryLimit::new(0),
        Err(PrimitiveError::InvalidHistoryLimit(0))
    ));
    assert!(matches!(
        HistoryLimit::new(6),
        Err(PrimitiveError::InvalidHistoryLimit(6))
    ));

    assert!(matches!(
        RequestTimeout::from_duration(Duration::ZERO),
        Err(PrimitiveError::InvalidTimeout(_))
    ));
    assert!(matches!(
        RequestTimeout::from_duration(Duration::from_secs(301)),
        Err(PrimitiveError::InvalidTimeout(_))
    ));

    for bad_temp in [-0.1_f32, 2.01, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(matches!(
            SamplingTemperature::new(bad_temp),
            Err(PrimitiveError::InvalidTemperature(_))
        ));
    }

    for bad_status in [0_u16, 99, 600, 999] {
        assert!(matches!(
            HttpStatusCode::new(bad_status),
            Err(PrimitiveError::InvalidHttpStatus(_))
        ));
    }

    assert!(matches!(
        ClarificationRound::new(0),
        Err(PrimitiveError::InvalidClarificationRound(0))
    ));
    assert!(matches!(
        ClarificationRound::new(4),
        Err(PrimitiveError::InvalidClarificationRound(4))
    ));
    let r1 = ClarificationRound::FIRST;
    let r2 = r1.next().unwrap();
    let r3 = r2.next().unwrap();
    assert_eq!(r3, ClarificationRound::MAX);
    assert!(r3.next().is_none());

    // AdjustmentChoice bounds (1..=3)
    for bad_choice in [0_u8, 4, 9, 255] {
        assert!(matches!(
            AdjustmentChoice::new(bad_choice),
            Err(PrimitiveError::InvalidAdjustmentChoice(c)) if c == bad_choice
        ));
    }
    let c1 = AdjustmentChoice::new(1).unwrap();
    let c3 = AdjustmentChoice::new(3).unwrap();
    assert_eq!(c1.as_index(), 0);
    assert_eq!(c3.as_index(), 2);
}

#[test]
fn command_parse_supports_propose_and_steer_choices_and_rejects_out_of_range() {
    assert_eq!(Command::parse("KEEP"), Command::Confirm);
    assert_eq!(Command::parse("keep"), Command::Confirm);
    assert_eq!(
        Command::parse("1"),
        Command::ApplyAdjustment(AdjustmentChoice::FIRST)
    );
    assert_eq!(
        Command::parse("ADJUST"),
        Command::ApplyAdjustment(AdjustmentChoice::FIRST)
    );
    assert_eq!(
        Command::parse("adjust 2"),
        Command::ApplyAdjustment(AdjustmentChoice::new(2).unwrap())
    );
    assert_eq!(
        Command::parse("3"),
        Command::ApplyAdjustment(AdjustmentChoice::new(3).unwrap())
    );
    // Out-of-range numbers do not produce ApplyAdjustment
    assert!(matches!(Command::parse("0"), Command::Proposal(_)));
    assert!(matches!(Command::parse("4"), Command::Proposal(_)));
    assert!(matches!(Command::parse("adjust 9"), Command::Proposal(_)));

    // Natural phrases starting with DONE/LATE/MISSED must NOT hijack as outcome IDs
    assert!(matches!(
        Command::parse("done by November 30"),
        Command::Proposal(_)
    ));
    assert!(matches!(
        Command::parse("late next week"),
        Command::Proposal(_)
    ));
    assert!(matches!(
        Command::parse("missed the meeting"),
        Command::Proposal(_)
    ));
    // Explicit IDs still parse as outcome commands
    assert!(matches!(
        Command::parse("DONE C-A1B2"),
        Command::RecordDone { .. }
    ));
    assert!(matches!(
        Command::parse("DONE #A1B2"),
        Command::RecordDone { .. }
    ));
    assert!(matches!(
        Command::parse("LATE 0042 vendor delayed"),
        Command::RecordLate { .. }
    ));

    // Natural status/memory questions parse as Command::Status
    for q in [
        "What is cooking?",
        "What commitments have I made recently",
        "What's pending?",
        "Show my commitments",
    ] {
        assert_eq!(
            Command::parse(q),
            Command::Status,
            "expected Status for {q:?}"
        );
    }

    // Vonage Sandbox join phrase must NOT be misparsed as ORG-ROBIN
    assert_eq!(Command::parse("Join robin clip"), Command::SandboxJoin);
    assert!(matches!(
        Command::parse("JOIN ORG-ACME Hans"),
        Command::JoinOrg { .. }
    ));
}

#[test]
fn format_sms_uses_natural_language_with_no_internal_jargon() {
    let low = Forecast::new(
        Likelihood::Low,
        RiskList::new(vec![RiskDriver::parse("zero buffer").unwrap()]).unwrap(),
        vec![
            Adjustment::parse("Cut scope to core MVP").unwrap(),
            Adjustment::parse("Dedicate 2 engineers full-time").unwrap(),
        ],
    )
    .unwrap();
    let sms = low.format_sms();
    assert!(sms.as_str().contains("Heads up"));
    assert!(sms.as_str().contains("Want to tighten it up?"));
    assert!(sms.as_str().contains("1) Cut scope to core MVP"));
    assert!(sms.as_str().contains("2) Dedicate 2 engineers full-time"));
    assert!(sms.as_str().contains("Reply 1-2 to apply"));
    assert!(!sms.as_str().contains("Pledge check:"));
    assert!(!sms.as_str().contains("Risks:"));

    let high = Forecast::new(Likelihood::High, RiskList::default(), vec![]).unwrap();
    assert!(high.format_sms().as_str().contains("Looks solid"));
    assert_eq!(Likelihood::OutOfScope.sms_badge(), "NEEDS CLARIFICATION");

    let base = ProposalText::parse("Kenneth will send the quote by Friday.").unwrap();
    let adj = Adjustment::parse("Confirm pricing input today").unwrap();
    let updated = base.apply_adjustment(&adj).unwrap();
    assert!(
        updated
            .as_str()
            .contains("Adjustment: Confirm pricing input today")
    );
}

#[test]
fn dialog_context_suggests_owners_dates_and_counterparty_ok_default() {
    // Negative primitive checks
    assert!(OwnerName::parse("   ").is_err());
    assert!(CounterpartyName::parse("").is_err());

    let phone = PhoneNumber::parse("+46701234567").unwrap();
    let history = vec![CommitmentRecord {
        id: CommitmentId::parse("C-0001").unwrap(),
        org_id: None,
        owner_phone: phone,
        responsible: Some(OwnerName::parse("Hans").unwrap()),
        counterparty: None,
        logged_by: None,
        proposal: ProposalText::parse("Hans will send the onboarding pack by Friday.").unwrap(),
        predicted_likelihood: Likelihood::High,
        created_at: Utc::now(),
        observed_at: Some(Utc::now()),
        outcome: OutcomeStatus::DeliveredOnTime,
    }];

    let owners = DialogContext::extract_recent_owners(&history, 2);
    assert_eq!(owners, vec![OwnerName::parse("Hans").unwrap()]);

    // Structured responsible extraction works for org teammates AND first-person promises
    let teammates = vec![
        pledge_domain::DisplayName::parse("Kenneth").unwrap(),
        pledge_domain::DisplayName::parse("Hans").unwrap(),
    ];
    let hans_prop =
        ProposalText::parse("Send the Oslo Bank contract by Nov 30, Hans takes it").unwrap();
    assert_eq!(
        DialogContext::extract_responsible(&hans_prop, &teammates, Some(&teammates[0])),
        Some(OwnerName::parse("Hans").unwrap())
    );
    let self_prop = ProposalText::parse("I will send the demo slides by Friday").unwrap();
    assert_eq!(
        DialogContext::extract_responsible(&self_prop, &teammates, Some(&teammates[0])),
        Some(OwnerName::parse("Kenneth").unwrap())
    );

    let proposal =
        ProposalText::parse("Send a contract for system 47111 to customer Oslo Bank").unwrap();
    let party = DialogContext::extract_counterparty(&proposal).unwrap();
    assert_eq!(party.as_str(), "Oslo Bank");

    let sat = chrono::DateTime::parse_from_rfc3339("2026-11-28T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let dates = DialogContext::suggest_dates(sat);
    assert_eq!(dates.len(), 2);
    assert_eq!(dates[0].label, "Monday (Nov 30)");
    assert_eq!(dates[1].label, "Friday (Dec 4)");

    let oos = Forecast::new(
        Likelihood::OutOfScope,
        RiskList::new(vec![
            RiskDriver::parse("Missing who's taking it on and when it's due").unwrap(),
        ])
        .unwrap(),
        vec![Adjustment::parse("Got it — who's taking this on, and when is it due?").unwrap()],
    )
    .unwrap();

    let ctx = DialogContext {
        proposal,
        forecast: oos,
        clarification_round: Some(ClarificationRound::FIRST),
        recent_owners: owners,
        suggested_dates: dates,
        counterparty: Some(party),
        applied_adjustment: None,
    };
    let sms = ctx.compose_fallback();
    assert!(sms.as_str().contains("Oslo Bank confirms OK"));
    assert!(sms.as_str().contains("you, Hans, or someone else"));
    assert!(
        sms.as_str()
            .contains("Monday (Nov 30), Friday (Dec 4), or another date")
    );
}

#[test]
fn forecast_negative_schema_contracts() {
    // Unknown field (`decision` is explicitly forbidden by scope.md)
    let with_decision = r#"{"success_likelihood":"low","decision":"decline","primary_risks":["x"],"recommended_adjustments":["y"]}"#;
    assert!(matches!(
        Forecast::parse_and_validate(with_decision),
        Err(ForecastError::InvalidJson(_))
    ));

    // >3 primary risks
    let four_risks = r#"{"success_likelihood":"low","primary_risks":["1","2","3","4"],"recommended_adjustments":["cut"]}"#;
    assert!(Forecast::parse_and_validate(four_risks).is_err());

    // Blank risk string
    let blank_risk = r#"{"success_likelihood":"medium","primary_risks":["   "],"recommended_adjustments":["buffer"]}"#;
    assert!(Forecast::parse_and_validate(blank_risk).is_err());

    // Incomplete out_of_scope (missing risks or adjustments)
    let oos_no_risks = r#"{"success_likelihood":"out_of_scope","primary_risks":[],"recommended_adjustments":["add deadline"]}"#;
    assert!(Forecast::parse_and_validate(oos_no_risks).is_err());

    let oos_no_adj = r#"{"success_likelihood":"out_of_scope","primary_risks":["missing deadline"],"recommended_adjustments":[]}"#;
    assert!(Forecast::parse_and_validate(oos_no_adj).is_err());

    // Invalid likelihood enum value
    let bad_enum =
        r#"{"success_likelihood":"very_high","primary_risks":[],"recommended_adjustments":[]}"#;
    assert!(Forecast::parse_and_validate(bad_enum).is_err());
}

#[test]
fn forecast_strips_markdown_fences_and_validates() {
    let fenced = "```json\n{\"success_likelihood\":\"high\",\"primary_risks\":[],\"recommended_adjustments\":[]}\n```";
    let forecast = Forecast::parse_and_validate(fenced).unwrap();
    assert_eq!(forecast.success_likelihood(), Likelihood::High);
    assert!(forecast.primary_risks().is_empty());
}

#[test]
fn build_model_input_caps_closed_history_to_limit() {
    let phone = PhoneNumber::parse("+46701234567").unwrap();
    let records: Vec<CommitmentRecord> = (0..7)
        .map(|i| CommitmentRecord {
            id: CommitmentId::parse(&format!("000{i}")).unwrap(),
            org_id: None,
            owner_phone: phone.clone(),
            responsible: None,
            counterparty: None,
            logged_by: None,
            proposal: ProposalText::parse(&format!("Deliverable {i} by Friday")).unwrap(),
            predicted_likelihood: Likelihood::Medium,
            created_at: Utc::now(),
            observed_at: Some(Utc::now()),
            outcome: OutcomeStatus::DeliveredOnTime,
        })
        .collect();

    let proposal = ProposalText::parse("Kenneth will email notes by Friday.").unwrap();
    let prompt = build_model_input(&proposal, &records, HistoryLimit::new(3).unwrap());
    assert!(prompt.as_str().contains("3. ["));
    assert!(!prompt.as_str().contains("4. ["));
}

// ---------------------------------------------------------------------------
// Property-based tests (proptest)
// ---------------------------------------------------------------------------

proptest! {
    #[test]
    fn phone_number_digits_always_normalized(digits in "[0-9]{7,15}") {
        let decorated = format!("+{} - {}", &digits[..3], &digits[3..]);
        let parsed = PhoneNumber::parse(&decorated).unwrap();
        prop_assert_eq!(parsed.as_str(), digits.as_str());
        prop_assert_eq!(parsed.to_string(), format!("+{digits}"));
        // Idempotent re-parse
        prop_assert_eq!(PhoneNumber::parse(parsed.as_str()).unwrap(), parsed);
    }

    #[test]
    fn phone_number_rejects_too_few_or_too_many_digits(
        short in "[0-9]{0,6}",
        long in "[0-9]{16,24}",
    ) {
        prop_assert!(PhoneNumber::parse(&short).is_err());
        prop_assert!(PhoneNumber::parse(&long).is_err());
    }

    #[test]
    fn commitment_id_normalization_is_idempotent(raw in "[a-zA-Z0-9]{1,12}") {
        let id = CommitmentId::parse(&format!("#{raw}")).unwrap();
        prop_assert!(id.as_str().starts_with("C-"));
        prop_assert_eq!(CommitmentId::parse(id.as_str()).unwrap(), id);
    }

    #[test]
    fn commitment_window_ordering_invariant(
        base_secs in 0_i64..2_000_000_000,
        delta_secs in -100_000_i64..100_000,
    ) {
        let promised = chrono::DateTime::from_timestamp(base_secs, 0).unwrap();
        let due = promised + TimeDelta::seconds(delta_secs);
        let result = CommitmentWindow::new(promised, due);
        if delta_secs >= 0 {
            let win = result.unwrap();
            prop_assert_eq!(win.span(), TimeDelta::seconds(delta_secs));
            prop_assert!(!win.is_overdue_at(due));
            prop_assert!(win.is_overdue_at(due + TimeDelta::seconds(1)));
        } else {
            prop_assert!(result.is_err());
        }
    }

    #[test]
    fn risk_list_never_exceeds_three(
        items in proptest::collection::vec("[a-zA-Z0-9 ]{1,30}", 0..8)
    ) {
        let drivers: Vec<RiskDriver> = items
            .iter()
            .filter_map(|s| RiskDriver::parse(s).ok())
            .collect();
        let count = drivers.len();
        let res = RiskList::new(drivers);
        if count <= 3 {
            prop_assert!(res.is_ok());
            prop_assert_eq!(res.unwrap().len(), count);
        } else {
            prop_assert!(res.is_err());
        }
    }

    #[test]
    fn forecast_json_round_trip_preserves_equality(
        likelihood_idx in 0_usize..4,
        raw_risks in proptest::collection::vec("[a-zA-Z0-9]{3,20}", 1..=3),
        raw_adjs in proptest::collection::vec("[a-zA-Z0-9]{3,20}", 1..=3),
    ) {
        let likelihood = [
            Likelihood::High,
            Likelihood::Medium,
            Likelihood::Low,
            Likelihood::OutOfScope,
        ][likelihood_idx];

        let risks = RiskList::new(
            raw_risks.into_iter().map(|s| RiskDriver::parse(&s).unwrap()).collect()
        ).unwrap();
        let adjs: Vec<Adjustment> = raw_adjs
            .into_iter()
            .map(|s| Adjustment::parse(&s).unwrap())
            .collect();

        let forecast = Forecast::new(likelihood, risks, adjs).unwrap();
        let json = serde_json::to_string(&forecast).unwrap();
        let parsed = Forecast::parse_and_validate(&json).unwrap();
        prop_assert_eq!(&parsed, &forecast);
        prop_assert!(!forecast.format_sms().as_str().is_empty());
    }

    #[test]
    fn command_parse_is_total_on_arbitrary_utf8(input in ".*") {
        let _cmd = Command::parse(&input);
    }
}
