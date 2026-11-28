use chrono::Utc;
use pledge_domain::{
    CommitmentId, CommitmentRecord, HistoryLimit, Likelihood, OutcomeStatus, PhoneNumber,
    ProposalText, build_model_input,
};
use pledge_inference::{HeuristicMockClient, ModelClient};

#[tokio::test]
async fn flags_missing_deadline_as_out_of_scope() {
    let client = HeuristicMockClient;
    let proposal = ProposalText::parse("Maybe improve the website sometime").unwrap();
    let prompt = build_model_input(&proposal, &[], HistoryLimit::MAX);
    let forecast = client.forecast(&prompt).await.unwrap();
    assert_eq!(forecast.success_likelihood(), Likelihood::OutOfScope);
    assert!(!forecast.primary_risks().is_empty());
    assert!(!forecast.recommended_adjustments().is_empty());
}

#[tokio::test]
async fn respects_fixed_deadline_in_adjustments() {
    let client = HeuristicMockClient;
    let phone = PhoneNumber::parse("+46701234567").unwrap();
    let history = vec![CommitmentRecord {
        id: CommitmentId::parse("C-0001").unwrap(),
        org_id: None,
        owner_phone: phone,
        responsible: None,
        counterparty: None,
        logged_by: None,
        proposal: ProposalText::parse("Q3 audit report by Nov 10").unwrap(),
        predicted_likelihood: Likelihood::Medium,
        created_at: Utc::now(),
        observed_at: Some(Utc::now()),
        outcome: OutcomeStatus::DeliveredLate { note: None },
    }];
    let proposal = ProposalText::parse(
        "Platform team will ship regulatory audit report by Friday (fixed deadline) with external vendor sign-off.",
    )
    .unwrap();
    let prompt = build_model_input(&proposal, &history, HistoryLimit::MAX);
    let forecast = client.forecast(&prompt).await.unwrap();
    assert_eq!(forecast.success_likelihood(), Likelihood::Low);
    assert!(
        forecast
            .recommended_adjustments()
            .iter()
            .any(|a| a.as_str().to_ascii_lowercase().contains("fixed deadline"))
    );
}

#[test]
fn strips_reasoning_think_blocks_from_local_model_output() {
    let raw = "<think>Checking deadline and history...</think>\n{\"success_likelihood\":\"high\",\"primary_risks\":[],\"recommended_adjustments\":[]}";
    let cleaned = pledge_inference::strip_think_blocks(raw);
    assert!(cleaned.starts_with("{\"success_likelihood\""));

    let sms_raw = "<think>drafting sms</think>\nLooks solid! Reply YES to track it.";
    assert_eq!(
        pledge_inference::strip_think_blocks(sms_raw),
        "Looks solid! Reply YES to track it."
    );
}
