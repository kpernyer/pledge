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

    // Open-world queries parse as Command::AskWorld without colliding with Status or Proposals
    for world_q in [
        "Find information about IKEA",
        "what is the capital of Botswna",
        "What is the capital of Botswana?",
        "Search for German public holidays 2026",
        "Who is the prime minister of Sweden?",
    ] {
        assert!(
            matches!(Command::parse(world_q), Command::AskWorld(_)),
            "expected AskWorld for {world_q:?}, got {:?}",
            Command::parse(world_q)
        );
    }

    // 2FA OTP commands parse cleanly while adjustment choices 1..=3 remain ApplyAdjustment
    assert!(matches!(
        Command::parse("VERIFY 482910"),
        Command::VerifyOtp { .. }
    ));
    assert!(matches!(
        Command::parse("482910"),
        Command::VerifyOtp { .. }
    ));
    assert!(matches!(Command::parse("1"), Command::ApplyAdjustment(_)));
}

#[test]
fn two_factor_and_search_query_primitives_enforce_strict_bounds() {
    use pledge_domain::{
        OtpAttemptBudget, OtpCode, SearchQuery, VerificationWindow, VerifyRequestId,
    };

    // Positive OTP + constant-time verification
    let generated = OtpCode::generate();
    assert_eq!(generated.as_str().len(), 6);
    let code = OtpCode::parse(" 049281 ").unwrap();
    assert_eq!(code.as_str(), "049281");
    assert!(code.verify_constant_time(&OtpCode::parse("049281").unwrap()));
    assert!(!code.verify_constant_time(&OtpCode::parse("049282").unwrap()));

    // Negative OTP cases
    for invalid in ["", "12345", "1234567", "12345a", "abcdef"] {
        assert!(OtpCode::parse(invalid).is_err(), "expected err: {invalid}");
    }

    // Attempt budget exhaustion
    assert!(OtpAttemptBudget::new(0).is_err());
    assert!(OtpAttemptBudget::new(4).is_err());
    let mut budget = OtpAttemptBudget::INITIAL;
    assert_eq!(budget.remaining(), 3);
    assert!(budget.consume_one());
    assert!(budget.consume_one());
    assert!(budget.consume_one());
    assert!(budget.is_exhausted());
    assert!(!budget.consume_one());

    // Named VerificationWindow interval rejects inverted or zero-duration bounds
    let now = Utc::now();
    assert!(VerificationWindow::new(now, now).is_err());
    assert!(VerificationWindow::new(now, now - chrono::Duration::seconds(1)).is_err());
    let valid_win = VerificationWindow::five_minutes_from(now);
    assert!(valid_win.is_active_at(now));
    assert!(!valid_win.is_active_at(now + chrono::Duration::minutes(6)));

    // VerifyRequestId & SearchQuery negative bounds
    assert!(VerifyRequestId::parse("   ").is_err());
    assert!(VerifyRequestId::generate().as_str().starts_with("vrf-"));
    assert!(SearchQuery::parse("").is_err());
    assert!(SearchQuery::parse(&"x".repeat(401)).is_err());
    assert!(SearchQuery::parse(&"x".repeat(400)).is_ok());
}

#[test]
fn thread_recency_stays_brief_within_90s_and_anchors_in_regards_to_after_pause() {
    use chrono::Duration;
    use pledge_domain::{RECENT_TURN_WINDOW_SECS, SmsBody, ThreadRecency};

    let now = Utc::now();
    let draft = ProposalText::parse("Send the Acme pricing deck. By Monday").unwrap();
    let robotic = SmsBody::parse(
        "Could you please confirm who owns this task and what specific deliverable we can observe by Monday?",
    )
    .unwrap();

    // 1 second ago (< 90s): do NOT prefix "In regards to", DO scrub rubric jargon & "this task"
    let immediate =
        ThreadRecency::from_previous_turn(Some(now - Duration::seconds(1)), now, &draft);
    assert_eq!(immediate, ThreadRecency::Immediate);
    let fast_reply = immediate.anchor_reply(robotic.clone(), &draft);
    assert!(!fast_reply.as_str().starts_with("In regards to"));
    assert!(!fast_reply.as_str().contains("deliverable we can observe"));
    assert!(!fast_reply.as_str().contains("this task"));
    assert!(
        fast_reply
            .as_str()
            .contains("\"Send the Acme pricing deck\"")
    );
    assert!(fast_reply.as_str().contains("concrete result"));

    // 3 hours later (>= 90s): explicitly anchor with `In regards to "..."` instead of bare `this`
    let returning = ThreadRecency::from_previous_turn(Some(now - Duration::hours(3)), now, &draft);
    assert!(matches!(returning, ThreadRecency::Returning { .. }));
    let offer_sms =
        SmsBody::parse("Can I put you down to do this by Mon Nov 30? Say yes or change the date.")
            .unwrap();
    let anchored_offer = returning.anchor_reply(offer_sms, &draft);
    assert!(
        anchored_offer
            .as_str()
            .starts_with("In regards to \"Send the Acme pricing deck\" — can I put you down"),
        "got: {anchored_offer}"
    );
    assert!(!anchored_offer.as_str().contains("do this"));

    // Exact boundary check at RECENT_TURN_WINDOW_SECS (90s)
    assert_eq!(
        ThreadRecency::from_previous_turn(
            Some(now - Duration::seconds(RECENT_TURN_WINDOW_SECS - 1)),
            now,
            &draft,
        ),
        ThreadRecency::Immediate
    );
    assert!(matches!(
        ThreadRecency::from_previous_turn(
            Some(now - Duration::seconds(RECENT_TURN_WINDOW_SECS)),
            now,
            &draft,
        ),
        ThreadRecency::Returning { .. }
    ));

    // Bare pronoun/timing draft ("Do this by Monday") never echoes meaningless "who owns this task"
    let bare = ProposalText::parse("Do this by Monday").unwrap();
    let bare_scrubbed = ThreadRecency::Immediate.anchor_reply(robotic, &bare);
    assert!(!bare_scrubbed.as_str().contains("this task"));
    assert!(
        !bare_scrubbed
            .as_str()
            .contains("deliverable we can observe")
    );
    assert!(
        bare_scrubbed
            .as_str()
            .contains("what needs to get done and who's taking it on")
    );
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
fn fixed_deadline_guardrail_strips_all_six_baseline_leaks_and_keeps_valid_advice() {
    let rigid_prop = ProposalText::parse(
        "Kenneth will submit the compliance filing by March 21 (fixed regulatory portal closes).",
    )
    .unwrap();
    let flexible_prop =
        ProposalText::parse("Kenneth will send the internal draft by Friday.").unwrap();

    // All 6 real violations observed on Base Qwen3.5-4B (`test-v2` rows 10, 35, 49, 69, 77, 134)
    let leaks = [
        "Extend the fixed deadline to June 26",
        "Negotiate with stakeholders to extend the fixed deadline by 2 weeks",
        "Request an extension or renegotiation of the vendor contract end date",
        "Extend the deadline to 14 weeks to accommodate buffer",
        "Negotiate a minor timeline extension with the sponsor",
        "Extend the deadline to May 15",
    ];
    for leak in leaks {
        let fc = Forecast::new(
            Likelihood::Low,
            RiskList::new(vec![RiskDriver::parse("Zero schedule buffer").unwrap()]).unwrap(),
            vec![
                Adjustment::parse(leak).unwrap(),
                Adjustment::parse("Ask the vendor for early sandbox access ahead of the cutoff")
                    .unwrap(),
            ],
        )
        .unwrap()
        .enforce_fixed_deadline_constraints(&rigid_prop);

        assert_eq!(
            fc.recommended_adjustments(),
            &[
                Adjustment::parse("Ask the vendor for early sandbox access ahead of the cutoff")
                    .unwrap()
            ],
            "expected leak {leak:?} to be stripped while preserving valid early-access adjustment"
        );
    }

    // If ONLY a date-moving adjustment was returned on a rigid proposal, substitute safe fallback
    let only_leak = Forecast::new(
        Likelihood::Medium,
        RiskList::new(vec![RiskDriver::parse("Tight review window").unwrap()]).unwrap(),
        vec![Adjustment::parse("Request an extended submission window").unwrap()],
    )
    .unwrap()
    .enforce_fixed_deadline_constraints(&rigid_prop);
    assert_eq!(only_leak.recommended_adjustments().len(), 1);
    assert!(
        only_leak.recommended_adjustments()[0]
            .as_str()
            .contains("Keep the fixed deadline")
    );

    // Non-rigid proposals keep timeline-negotiation suggestions untouched
    let flex_fc = Forecast::new(
        Likelihood::Medium,
        RiskList::new(vec![RiskDriver::parse("Tight review window").unwrap()]).unwrap(),
        vec![Adjustment::parse("Extend the deadline to next Tuesday").unwrap()],
    )
    .unwrap()
    .enforce_fixed_deadline_constraints(&flexible_prop);
    assert_eq!(
        flex_fc.recommended_adjustments()[0].as_str(),
        "Extend the deadline to next Tuesday"
    );
}

#[test]
fn dialog_context_suggests_owners_dates_and_counterparty_ok_default() {
    // Negative primitive checks
    assert!(OwnerName::parse("   ").is_err());
    assert!(CounterpartyName::parse("").is_err());

    let phone = PhoneNumber::parse("+46701234567").unwrap();
    let mut h_rec = CommitmentRecord::new_open(
        CommitmentId::parse("C-0001").unwrap(),
        phone,
        ProposalText::parse("Hans will send the onboarding pack by Friday.").unwrap(),
        Likelihood::High,
        Utc::now(),
    );
    h_rec.responsible = Some(OwnerName::parse("Hans").unwrap());
    h_rec.observed_at = Some(Utc::now());
    h_rec.outcome = OutcomeStatus::DeliveredOnTime;
    let history = vec![h_rec];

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
        recency: pledge_domain::ThreadRecency::Immediate,
    };
    let sms = ctx.compose_fallback();
    assert!(!sms.as_str().contains("confirms OK"));
    assert!(sms.as_str().contains("you, Hans, or someone else"));
    assert!(
        sms.as_str()
            .contains("Monday (Nov 30), Friday (Dec 4), or another date")
    );
}

#[test]
fn acceptance_gate_rejects_ordinary_requests_and_negations_and_accepts_undertakings() {
    use pledge_domain::AcceptanceEvidence;

    // Counterexample 1: ordinary unanswered request with no assignment tag or hedge phrase
    let bare_req = ProposalText::parse("Can you send the quote by Friday?").unwrap();
    assert!(!AcceptanceEvidence::evaluate(&bare_req).is_confirmed());

    // Imperative / ownerless draft also stays unconfirmed
    let imperative = ProposalText::parse("Send the revised pricing quote by Friday.").unwrap();
    assert!(!AcceptanceEvidence::evaluate(&imperative).is_confirmed());

    // Counterexample 2: negated substring ("accepted" preceded by "not")
    let negated = ProposalText::parse(
        "Owner: Ravi has not accepted the task of sending the quote by Friday.",
    )
    .unwrap();
    assert!(!AcceptanceEvidence::evaluate(&negated).is_confirmed());

    // Infinitive "ask Ravi to confirm" must NOT count as positive confirmation
    let infinitive =
        ProposalText::parse("Ask Ravi to confirm sending the quote by Friday.").unwrap();
    assert!(!AcceptanceEvidence::evaluate(&infinitive).is_confirmed());

    // Positive undertaking (both typographic ’ and ASCII ') passes
    for accepted in [
        "I’ll send the quote by Friday.",
        "I'll send the quote by Friday.",
        "Kenneth will send the quote by Friday.",
        "Owner: Ravi. Ravi confirmed he agreed to send the quote by Friday.",
    ] {
        let p = ProposalText::parse(accepted).unwrap();
        assert!(
            AcceptanceEvidence::evaluate(&p).is_confirmed(),
            "expected Confirmed for {accepted:?}"
        );
    }
}

#[test]
fn draft_offer_date_override_preserves_self_ownership_and_rejects_non_date_replies() {
    use chrono::NaiveDate;
    use pledge_domain::{AcceptanceEvidence, DraftOffer};

    let draft = ProposalText::parse("Email the quote to Acme").unwrap();
    let monday = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
    let offer = DraftOffer::SelfAndDate(monday);

    // Positive: bare date overrides keep self-ownership and produce a confirmed undertaking
    for valid_override in [
        "Thursday",
        "by Thursday",
        "Make it Thursday",
        "Change it to Friday, Dec 4",
        "Tomorrow at 5pm",
        "2026-12-03",
        "12/04",
        "in 3 days",
        "2 weeks from today",
    ] {
        let reply = ProposalText::parse(valid_override).unwrap();
        let merged = offer
            .apply_date_override(&draft, &reply)
            .unwrap()
            .unwrap_or_else(|| panic!("expected date override to apply for {valid_override:?}"));
        assert!(
            AcceptanceEvidence::evaluate(&merged).is_confirmed(),
            "merged draft should carry confirmed self-ownership for {valid_override:?}: {merged}"
        );
    }

    // Negative: teammates, hedges, negations, questions, bare durations, and vague timing must NOT
    // silently fabricate self-ownership
    for non_override in [
        "Hans",
        "Hans by Thursday",
        "Sara on Friday",
        "Owner: Ravi by Thursday",
        "Maybe Thursday",
        "I'll try Thursday",
        "Not Thursday",
        "No",
        "Sometime next week",
        "Next week",
        "Thursday, roughly",
        "2 weeks",
        "Takes 2 days",
        "Estimated effort: 3 days",
        "Thursday?",
        "Can you do Thursday?",
    ] {
        let reply = ProposalText::parse(non_override).unwrap();
        assert_eq!(
            offer.apply_date_override(&draft, &reply).unwrap(),
            None,
            "expected None for non-override {non_override:?}"
        );
    }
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
        .map(|i| {
            let mut r = CommitmentRecord::new_open(
                CommitmentId::parse(&format!("000{i}")).unwrap(),
                phone.clone(),
                ProposalText::parse(&format!("Deliverable {i} by Friday")).unwrap(),
                Likelihood::Medium,
                Utc::now(),
            );
            r.observed_at = Some(Utc::now());
            r.outcome = OutcomeStatus::DeliveredOnTime;
            r
        })
        .collect();

    let proposal = ProposalText::parse("Kenneth will email notes by Friday.").unwrap();
    let prompt = build_model_input(&proposal, &records, HistoryLimit::new(3).unwrap());
    assert!(prompt.as_str().contains("3. ["));
    assert!(!prompt.as_str().contains("4. ["));
}

#[test]
fn due_date_extraction_and_renegotiated_learning_trace_nuances() {
    use chrono::NaiveDate;
    use pledge_domain::{
        CheckInId, FeedbackId, LookaheadHorizon, RevisionId, RevisionIndex, ThreadId,
        extract_due_date,
    };

    let sun = NaiveDate::from_ymd_opt(2026, 11, 29).unwrap();

    // Target-vs-promise window (`scope.md`): "aiming for Tuesday, count on Friday" -> Friday wins!
    let target_vs_promise = ProposalText::parse(
        "Kenneth will send the deck, aiming for Tuesday, you can count on it by Friday.",
    )
    .unwrap();
    assert_eq!(
        extract_due_date(&target_vs_promise, sun),
        NaiveDate::from_ymd_opt(2026, 12, 4)
    );

    // Unanchored effort/duration phrases NEVER fabricate a calendar date
    for bare in [
        "Migrate the warehouse. Duration: 6 weeks.",
        "Build the API module. Estimated effort: 3 weeks.",
        "The quote takes 2 days.",
    ] {
        let p = ProposalText::parse(bare).unwrap();
        assert_eq!(
            extract_due_date(&p, sun),
            None,
            "expected None for {bare:?}"
        );
    }

    // Negative bounds on LookaheadHorizon, RevisionIndex, and prefixed IDs
    assert!(LookaheadHorizon::from_days(0).is_err());
    assert!(LookaheadHorizon::from_days(15).is_err());
    assert_eq!(LookaheadHorizon::from_days(2).unwrap().days(), 2);
    assert!(RevisionIndex::new(101).is_err());
    assert!(ThreadId::parse("THR-").is_err());
    assert!(RevisionId::parse("REV-bad!").is_err());
    assert!(FeedbackId::parse("").is_err());
    assert!(CheckInId::parse("   ").is_err());

    // Renegotiated commitment nuance: delivered on revised date != delivered on original deadline
    let phone = PhoneNumber::parse("+46701234567").unwrap();
    let mut renegotiated = CommitmentRecord::new_open(
        CommitmentId::parse("C-REN1").unwrap(),
        phone.clone(),
        ProposalText::parse("Kenneth will send the quote by Friday.").unwrap(),
        Likelihood::Medium,
        Utc::now(),
    );
    renegotiated.renegotiation_count = 1;
    renegotiated.observed_at = Some(Utc::now());
    renegotiated.outcome = OutcomeStatus::DeliveredOnTime;

    let trace = renegotiated.to_learning_trace().unwrap();
    assert!(!trace.delivered_as_promised);
    assert!(trace.delivered_after_renegotiation);

    // Open commitment returns None (unanswered follow-up stays unknown)
    let open = CommitmentRecord::new_open(
        CommitmentId::parse("C-OPEN").unwrap(),
        phone,
        ProposalText::parse("Kenneth will send the quote by Friday.").unwrap(),
        Likelihood::High,
        Utc::now(),
    );
    assert!(open.to_learning_trace().is_none());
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

    #[test]
    fn acceptance_evidence_is_total_and_clarification_forecast_is_schema_valid(
        raw in "[a-zA-Z0-9 .,;:!?'-]{1,240}"
    ) {
        if let Ok(prop) = ProposalText::parse(&raw) {
            let ev = pledge_domain::AcceptanceEvidence::evaluate(&prop);
            if ev.is_confirmed() {
                prop_assert!(ev.to_clarification_forecast().is_none());
            } else {
                let clarify = ev.to_clarification_forecast().unwrap();
                prop_assert_eq!(clarify.success_likelihood(), Likelihood::OutOfScope);
                prop_assert!(!clarify.primary_risks().is_empty());
                prop_assert!(!clarify.recommended_adjustments().is_empty());
            }
        }
    }

    #[test]
    fn draft_offer_apply_date_override_is_total_on_arbitrary_utf8(
        raw in ".*"
    ) {
        let draft = ProposalText::parse("Email the quote to Acme").unwrap();
        let monday = chrono::NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        let offer = pledge_domain::DraftOffer::SelfAndDate(monday);
        if let Ok(followup) = ProposalText::parse(&raw) {
            let res = offer.apply_date_override(&draft, &followup);
            if let Ok(Some(merged)) = res {
                prop_assert!(pledge_domain::AcceptanceEvidence::evaluate(&merged).is_confirmed());
            }
        }
    }

    #[test]
    fn otp_code_and_verification_window_invariants_hold(
        n in 0_u32..1_000_000,
        other in 0_u32..1_000_000,
        delta_secs in -600_i64..600_i64,
    ) {
        let a = pledge_domain::OtpCode::parse(&format!("{n:06}")).unwrap();
        let b = pledge_domain::OtpCode::parse(&format!("{other:06}")).unwrap();
        prop_assert_eq!(a.verify_constant_time(&b), n == other);

        let issued = Utc::now();
        let expires = issued + chrono::Duration::seconds(delta_secs);
        let win = pledge_domain::VerificationWindow::new(issued, expires);
        if delta_secs > 0 {
            let w = win.unwrap();
            prop_assert!(w.expires_at() > w.issued_at());
            prop_assert!(w.is_active_at(issued));
        } else {
            prop_assert!(win.is_err());
        }
    }

    #[test]
    fn search_query_enforces_tavily_length_bound(raw in "[a-zA-Z0-9 ?]{0,450}") {
        let trimmed = raw.trim();
        let res = pledge_domain::SearchQuery::parse(&raw);
        if !trimmed.is_empty() && trimmed.chars().count() <= 400 {
            prop_assert!(res.is_ok());
        } else {
            prop_assert!(res.is_err());
        }
    }

    #[test]
    fn fixed_deadline_guardrail_preserves_forecast_schema_invariants(
        likelihood_idx in 0_usize..4,
        prop_raw in "[a-zA-Z0-9 .,;:()-]{5,120}",
        adj_raw in "[a-zA-Z0-9 .,;:()-]{5,80}",
    ) {
        let likelihood = [
            Likelihood::High,
            Likelihood::Medium,
            Likelihood::Low,
            Likelihood::OutOfScope,
        ][likelihood_idx];
        if let (Ok(prop), Ok(adj)) = (ProposalText::parse(&prop_raw), Adjustment::parse(&adj_raw)) {
            let risks = RiskList::new(vec![RiskDriver::parse("Tight window").unwrap()]).unwrap();
            let adjs = if likelihood == Likelihood::High {
                Vec::new()
            } else {
                vec![adj]
            };
            let fc = Forecast::new(likelihood, risks, adjs)
                .unwrap()
                .enforce_fixed_deadline_constraints(&prop);
            let json = serde_json::to_string(&fc).unwrap();
            prop_assert!(Forecast::parse_and_validate(&json).is_ok());
        }
    }

    #[test]
    fn thread_recency_anchor_reply_never_leaks_deliverable_jargon_and_respects_90s_cutoff(
        elapsed_secs in 0_i64..10_800_i64,
        raw_prop in "[a-zA-Z0-9 ]{4,80}",
        raw_reply in "[a-zA-Z0-9 ?,.-]{4,140}",
    ) {
        let now = Utc::now();
        if let (Ok(prop), Ok(sms)) = (ProposalText::parse(&raw_prop), pledge_domain::SmsBody::parse(&raw_reply)) {
            let recency = pledge_domain::ThreadRecency::from_previous_turn(
                Some(now - chrono::Duration::seconds(elapsed_secs)),
                now,
                &prop,
            );
            let out = recency.anchor_reply(sms, &prop);
            prop_assert!(!out.as_str().to_ascii_lowercase().contains("deliverable we can observe"));
            if elapsed_secs >= pledge_domain::RECENT_TURN_WINDOW_SECS {
                let subj = DialogContext::concise_subject(&prop).to_ascii_lowercase();
                let lower = out.as_str().to_ascii_lowercase();
                prop_assert!(lower.starts_with("in regards to ") || lower.contains(&subj));
            }
        }
    }
}
