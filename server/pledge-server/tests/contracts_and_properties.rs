use std::sync::Arc;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use pledge_domain::{Forecast, HttpStatusCode, ModelPrompt, PhoneNumber};
use pledge_inference::{HeuristicMockClient, InferenceError, ModelClient};
use pledge_server::{AppService, http};
use pledge_store::JsonFileStore;
use pledge_transport::StdoutTransport;
use proptest::prelude::*;
use tower::ServiceExt;

struct FailingModelClient;

#[async_trait]
impl ModelClient for FailingModelClient {
    fn backend_name(&self) -> String {
        "failing-mock".to_string()
    }

    async fn forecast(&self, _prompt: &ModelPrompt) -> Result<Forecast, InferenceError> {
        Err(InferenceError::UpstreamStatus {
            status: HttpStatusCode::new(503).unwrap(),
            body: "model unavailable".to_string(),
        })
    }
}

fn test_service() -> AppService {
    AppService::new(
        Arc::new(HeuristicMockClient),
        Arc::new(JsonFileStore::in_memory()),
        Arc::new(StdoutTransport),
    )
}

#[tokio::test]
async fn full_sms_session_lifecycle() {
    let svc = test_service();
    let phone = PhoneNumber::parse("+46701234567").unwrap();

    let r1 = svc
        .handle_inbound_sms(
            &phone,
            "Kenneth will email the revised Acme quote by Friday.",
        )
        .await
        .unwrap()
        .unwrap();
    assert!(r1.as_str().contains("Looks doable"));
    assert!(r1.as_str().contains("YES to track it as-is"));

    let r2 = svc
        .handle_inbound_sms(&phone, "YES")
        .await
        .unwrap()
        .unwrap();
    assert!(r2.as_str().contains("Tracked as C-"));

    let id = r2
        .as_str()
        .split_whitespace()
        .find(|tok| tok.starts_with("C-"))
        .unwrap()
        .to_string();

    let r3 = svc
        .handle_inbound_sms(&phone, "STATUS")
        .await
        .unwrap()
        .unwrap();
    assert!(r3.as_str().contains(&id));

    let r4 = svc
        .handle_inbound_sms(&phone, &format!("DONE {id}"))
        .await
        .unwrap()
        .unwrap();
    assert!(r4.as_str().contains("delivered on time"));

    let traces = svc.export_learning_traces().await.unwrap();
    assert_eq!(traces.len(), 1);
    assert!(traces[0].delivered_as_promised);
    assert_eq!(
        traces[0].proposal.as_str(),
        "Kenneth will email the revised Acme quote by Friday."
    );
}

#[tokio::test]
async fn forgiving_multi_turn_clarification_merges_and_advises() {
    let svc = test_service();
    let phone = PhoneNumber::parse("+46701234568").unwrap();

    // Turn 1: missing owner & due date -> natural question, suggests owner + dates + counterparty OK
    let t1 = svc
        .process_message(
            &phone,
            "Send a contract for system 47111 to customer Oslo Bank",
        )
        .await
        .unwrap();
    assert!(t1.as_str().contains("put you down"));
    assert!(t1.as_str().contains("change the date"));
    assert!(!t1.as_str().contains("Tracked as"));

    // Turn 2: supplies owner -> asks ONLY for the due date with concrete suggestions
    let t2 = svc
        .process_message(
            &phone,
            "Hans owns it. Oslo need to confirm that they received it",
        )
        .await
        .unwrap();
    assert!(t2.as_str().contains("If work starts today"));
    assert!(t2.as_str().contains("a better date"));
    assert!(!t2.as_str().contains("someone else"));

    // Turn 3: "done by November 30" must NOT parse as RecordDone C-BY!
    let t3 = svc
        .process_message(&phone, "done by November 30")
        .await
        .unwrap();
    assert!(t3.as_str().contains("Looks doable"));
    assert!(!t3.as_str().contains("C-BY"));

    // Confirming now tracks the merged commitment
    let locked = svc.process_message(&phone, "YES").await.unwrap();
    assert!(locked.as_str().contains("Tracked as C-"));

    // Next incomplete commitment from the same phone now suggests Hans as a recent owner!
    let next_t1 = svc
        .process_message(&phone, "Send the updated SLA to customer Nordea")
        .await
        .unwrap();
    assert!(next_t1.as_str().contains("put you down"));
    assert!(next_t1.as_str().contains("like Hans"));
}

#[tokio::test]
async fn forgiving_clarification_resets_gracefully_after_three_vague_turns() {
    let svc = test_service();
    let phone = PhoneNumber::parse("+46701234569").unwrap();

    let t1 = svc.process_message(&phone, "hmm").await.unwrap();
    assert!(t1.as_str().contains("What's the promise"));

    let t2 = svc.process_message(&phone, "not sure").await.unwrap();
    assert!(t2.as_str().contains("NO to start over"));

    let t3 = svc.process_message(&phone, "maybe later").await.unwrap();
    assert!(t3.as_str().contains("NO to start over"));

    // 4th vague turn resets gracefully with a natural example
    let t4 = svc.process_message(&phone, "still vague").await.unwrap();
    assert!(t4.as_str().contains("start fresh"));
    assert!(t4.as_str().contains("Oslo Bank"));
}

#[tokio::test]
async fn low_or_medium_propose_and_steer_applies_adjustment_and_merges_tweaks() {
    let svc = test_service();
    let phone = PhoneNumber::parse("+46701234570").unwrap();

    // Risky proposal triggers MEDIUM/LOW with numbered adjustment options
    let t1 = svc
        .process_message(
            &phone,
            "Platform team will migrate billing by fixed deadline Friday with zero buffer and shared staff.",
        )
        .await
        .unwrap();
    assert!(t1.as_str().contains("Want to tighten it up?"));
    assert!(t1.as_str().contains("1) "));

    // One-tap "1" applies the first suggested adjustment and immediately re-forecasts
    let t2 = svc.process_message(&phone, "1").await.unwrap();
    assert!(t2.as_str().contains("Updated with:"));

    // Free-text tweak in AwaitingConfirmation merges onto the pending proposal (does NOT wipe it!)
    let t3 = svc
        .process_message(&phone, "Also add a Thursday dry-run checkpoint")
        .await
        .unwrap();
    assert!(t3.as_str().contains("Want to tighten it up?"));

    // KEEP consciously locks in the adjusted commitment
    let locked = svc.process_message(&phone, "KEEP").await.unwrap();
    assert!(locked.as_str().contains("Tracked as C-"));

    // Verify STATUS shows the merged adjustment & tweak on the saved commitment
    let status = svc.process_message(&phone, "STATUS").await.unwrap();
    assert!(status.as_str().contains("Adjustment:"));
    assert!(status.as_str().contains("Thursday dry-run checkpoint"));
}

#[tokio::test]
async fn apply_adjustment_negative_contracts() {
    let svc = test_service();
    let phone = PhoneNumber::parse("+46701234571").unwrap();

    // Replying "1" while Idle gives a helpful prompt and does not error
    let idle_reply = svc.process_message(&phone, "1").await.unwrap();
    assert!(
        idle_reply
            .as_str()
            .contains("No pending commitment to adjust")
    );

    // Proposal with only 1 adjustment (medium: zero history)
    let t1 = svc
        .process_message(
            &phone,
            "Kenneth will email the revised Acme quote by Friday.",
        )
        .await
        .unwrap();
    assert!(t1.as_str().contains("Looks doable"));

    // Selecting option 3 when fewer than 3 options were offered keeps session pending
    let bad_opt = svc.process_message(&phone, "3").await.unwrap();
    assert!(bad_opt.as_str().contains("Option 3 isn't listed"));

    // User can still lock in with YES right after
    let locked = svc.process_message(&phone, "YES").await.unwrap();
    assert!(locked.as_str().contains("Tracked as C-"));
}

#[tokio::test]
async fn stale_pending_session_is_acknowledged_instead_of_silently_merged() {
    use chrono::{Duration, Utc};
    use pledge_domain::{
        Adjustment, ClarificationRound, Likelihood, ProposalText, RiskDriver, RiskList, Session,
        SessionState,
    };
    use pledge_store::Store;

    let store = Arc::new(JsonFileStore::in_memory());
    let phone = PhoneNumber::parse("+46701234572").unwrap();

    // Seed a Clarifying session from 20 minutes ago
    let old_forecast = Forecast::new(
        Likelihood::OutOfScope,
        RiskList::new(vec![RiskDriver::parse("No due date yet").unwrap()]).unwrap(),
        vec![Adjustment::parse("When is it due?").unwrap()],
    )
    .unwrap();
    let mut stale_session = Session::new(phone.clone(), Utc::now() - Duration::minutes(20));
    stale_session.state = SessionState::Clarifying {
        draft: ProposalText::parse("Send a contract for system 47111 to customer Oslo Bank")
            .unwrap(),
        round: ClarificationRound::FIRST,
        last_forecast: old_forecast,
        offer: None,
    };
    store.save_session(stale_session).await.unwrap();

    let svc = AppService::new(
        Arc::new(HeuristicMockClient),
        store,
        Arc::new(StdoutTransport),
    );

    // An unrelated non-status message after 20 min acknowledges the pending draft instead of merging!
    let reply = svc
        .process_message(&phone, "We should review Q4 pricing soon")
        .await
        .unwrap();
    assert!(reply.as_str().contains("from last session"));
    assert!(reply.as_str().contains("Oslo Bank"));
    assert!(reply.as_str().contains("NO to drop it"));
}

#[tokio::test]
async fn multi_topic_persistence_and_natural_status_questions_in_turso() {
    let store = Arc::new(pledge_store::TursoStore::in_memory().await.unwrap());
    let svc = AppService::new(
        Arc::new(HeuristicMockClient),
        store,
        Arc::new(StdoutTransport),
    );
    let phone = PhoneNumber::parse("+46701234573").unwrap();

    // 1. Start Topic A (Oslo Bank)
    let t1 = svc
        .process_message(
            &phone,
            "Send a contract for system 47111 to customer Oslo Bank",
        )
        .await
        .unwrap();
    assert!(t1.as_str().contains("put you down"));

    // 2. Ask natural questions — answered from TursoDB without polluting Oslo Bank!
    let q1 = svc
        .process_message(&phone, "What is cooking?")
        .await
        .unwrap();
    assert!(q1.as_str().contains("In-progress topics:"));
    assert!(q1.as_str().contains("Oslo Bank"));

    let q2 = svc
        .process_message(&phone, "What commitments have I made recently")
        .await
        .unwrap();
    assert!(q2.as_str().contains("Oslo Bank"));

    // 3. Introduce Topic B (Nordea) — parks Oslo Bank instead of colliding!
    let t2 = svc
        .process_message(&phone, "Send the updated SLA to customer Nordea")
        .await
        .unwrap();
    assert!(t2.as_str().contains("Parked Oslo Bank for later"));
    assert!(t2.as_str().contains("put you down"));

    // 4. STATUS shows both Nordea (active) and Oslo Bank (parked)
    let st = svc.process_message(&phone, "STATUS").await.unwrap();
    assert!(st.as_str().contains("Nordea"));
    assert!(st.as_str().contains("Oslo Bank (parked)"));

    // 5. Mention Oslo Bank again — resumes Oslo Bank (parking Nordea) and forecasts!
    let t3 = svc
        .process_message(&phone, "Oslo Bank: Hans owns it, done by Nov 30")
        .await
        .unwrap();
    assert!(t3.as_str().contains("Picking back up Oslo Bank"));
    assert!(t3.as_str().contains("Looks doable"));

    // 6. Lock Oslo Bank — reminds user that Nordea is still parked
    let locked = svc.process_message(&phone, "YES").await.unwrap();
    assert!(locked.as_str().contains("Tracked as C-"));
    assert!(locked.as_str().contains("Still parked: Nordea"));
}

#[tokio::test]
async fn org_shared_memory_teammate_suggestions_and_stop_compliance() {
    let store = Arc::new(pledge_store::TursoStore::in_memory().await.unwrap());
    let svc = AppService::new(
        Arc::new(HeuristicMockClient),
        store,
        Arc::new(StdoutTransport),
    );
    let phone1 = PhoneNumber::parse("+46701111111").unwrap();
    let phone2 = PhoneNumber::parse("+46702222222").unwrap();

    // Phone 1 creates org over WhatsApp/SMS
    let created = svc
        .process_message(&phone1, "CREATE Acme Nordic | Kenneth")
        .await
        .unwrap();
    assert!(created.as_str().contains("Created Acme Nordic (ORG-"));
    let org_id = created
        .as_str()
        .split_whitespace()
        .find(|tok| tok.starts_with("ORG-"))
        .unwrap()
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '-')
        .to_string();

    // Phone 2 joins the same org
    let joined = svc
        .process_message(&phone2, &format!("JOIN {org_id} Hans"))
        .await
        .unwrap();
    assert!(joined.as_str().contains("Welcome Hans"));
    assert!(joined.as_str().contains("Acme Nordic"));

    // Phone 2 starts an incomplete promise -> automatically suggests teammate Kenneth!
    let t1 = svc
        .process_message(&phone2, "Send the updated SLA to customer Nordea")
        .await
        .unwrap();
    assert!(t1.as_str().contains("like Kenneth"));

    // Phone 1 locks a commitment -> Phone 2 can see it in org STATUS and close it!
    let _ = svc
        .process_message(&phone1, "Kenneth will send Q4 slides by Friday")
        .await
        .unwrap();
    let locked = svc.process_message(&phone1, "YES").await.unwrap();
    let cid = locked
        .as_str()
        .split_whitespace()
        .find(|tok| tok.starts_with("C-"))
        .unwrap()
        .to_string();

    let status2 = svc.process_message(&phone2, "STATUS").await.unwrap();
    assert!(status2.as_str().contains("Org: Acme Nordic"));
    assert!(status2.as_str().contains(&cid));

    let closed_by_teammate = svc
        .process_message(&phone2, &format!("DONE {cid}"))
        .await
        .unwrap();
    assert!(closed_by_teammate.as_str().contains("delivered on time"));

    // STOP compliance: Phone 2 opts out -> subsequent inbound messages send no outbound reply until START
    let stop_reply = svc.handle_inbound_sms(&phone2, "STOP").await.unwrap();
    assert!(stop_reply.unwrap().as_str().contains("opted out"));
    let silenced = svc
        .handle_inbound_sms(&phone2, "What is cooking?")
        .await
        .unwrap();
    assert!(silenced.is_none());
    let resumed = svc.handle_inbound_sms(&phone2, "START").await.unwrap();
    assert!(resumed.unwrap().as_str().contains("re-enabled"));
}

#[tokio::test]
async fn vonage_webhook_deduplicates_retries_by_message_uuid() {
    let app = http::router(test_service());
    let payload = r#"{"message_uuid":"dup-uuid-1","from":"46701234567","to":"14157386102","text":"What is cooking?"}"#;

    let first = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/webhooks/vonage/inbound")
                .header("content-type", "application/json")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let first_body = first.into_body().collect().await.unwrap().to_bytes();
    assert!(
        std::str::from_utf8(&first_body)
            .unwrap()
            .contains(r#""duplicate":false"#)
    );

    // Retry with identical message_uuid is safely ignored as duplicate
    let retry = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/webhooks/vonage/inbound")
                .header("content-type", "application/json")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(retry.status(), StatusCode::OK);
    let retry_body = retry.into_body().collect().await.unwrap().to_bytes();
    assert!(
        std::str::from_utf8(&retry_body)
            .unwrap()
            .contains(r#""duplicate":true"#)
    );
}

#[tokio::test]
async fn http_health_and_forecast_positive_contracts() {
    let app = http::router(test_service());

    let health_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health_resp.status(), StatusCode::OK);

    let traces_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/traces")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(traces_resp.status(), StatusCode::OK);

    let forecast_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/forecast")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"proposal":"Kenneth will email the revised quote by Friday."}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forecast_resp.status(), StatusCode::OK);
    let body = forecast_resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes();
    let parsed = Forecast::parse_and_validate(std::str::from_utf8(&body).unwrap()).unwrap();
    assert_eq!(
        parsed.success_likelihood(),
        pledge_domain::Likelihood::Medium
    );
}

#[tokio::test]
async fn http_negative_contracts_reject_invalid_inputs_and_surface_upstream_errors() {
    let app = http::router(test_service());

    // Empty proposal -> 400 Bad Request
    let empty_prop = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/forecast")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"proposal":"   "}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(empty_prop.status(), StatusCode::BAD_REQUEST);

    // Invalid phone number on /api/v1/forecast -> 400 Bad Request
    let bad_phone = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/forecast")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"phone":"123","proposal":"Kenneth will send notes by Friday"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_phone.status(), StatusCode::BAD_REQUEST);

    // Invalid phone number on Vonage inbound webhook -> 400 Bad Request
    let bad_vonage = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/webhooks/vonage/inbound")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"message_uuid":"m-1","from":"12","to":"46700000000","text":"hi"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_vonage.status(), StatusCode::BAD_REQUEST);

    // Non-text Vonage message is safely ignored with 200 OK
    let non_text = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/webhooks/vonage/inbound")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"message_uuid":"m-2","from":"46701234567","to":"46700000000"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(non_text.status(), StatusCode::OK);

    // Upstream model failure -> 500 Internal Server Error
    let failing_svc = AppService::new(
        Arc::new(FailingModelClient),
        Arc::new(JsonFileStore::in_memory()),
        Arc::new(StdoutTransport),
    );
    let failing_app = http::router(failing_svc);
    let upstream_err = failing_app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/forecast")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"proposal":"Kenneth will send notes by Friday"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(upstream_err.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

/// Simulates a commitment-centric v2 model that always scores feasibility as `High`
/// without inspecting conversational speaker acceptance.
struct AlwaysHighFeasibilityV2Model;

#[async_trait]
impl ModelClient for AlwaysHighFeasibilityV2Model {
    fn backend_name(&self) -> String {
        "v2-feasibility-mock".to_string()
    }

    async fn forecast(&self, _prompt: &ModelPrompt) -> Result<Forecast, InferenceError> {
        Ok(Forecast::new(
            pledge_domain::Likelihood::High,
            pledge_domain::RiskList::new(vec![
                pledge_domain::RiskDriver::parse("Tight review turnaround").unwrap(),
            ])
            .unwrap(),
            Vec::new(),
        )
        .unwrap())
    }
}

#[tokio::test]
async fn v2_feasibility_model_gates_ravi_unanswered_request_until_accepted() {
    use pledge_domain::{Likelihood, ProposalText};

    let svc = AppService::new(
        Arc::new(AlwaysHighFeasibilityV2Model),
        Arc::new(JsonFileStore::in_memory()),
        Arc::new(StdoutTransport),
    );

    let ravi_raw = "Proposed commitment: Owner: Ravi (sales engineer). Deliverable: Revised pricing quote for the Meridian account, sent as a PDF to the account exec. Deadline: Wednesday, November 5. Context: The account exec messaged Ravi: 'Can you get me the revised quote by Wednesday?' Ravi hasn't replied yet.";
    let ravi_prop = ProposalText::parse(ravi_raw).unwrap();

    let direct_ravi = svc.forecast_direct(None, &ravi_prop).await.unwrap();
    assert_eq!(direct_ravi.success_likelihood(), Likelihood::OutOfScope);
    let draft_ravi = svc
        .assess_draft_feasibility(None, &ravi_prop)
        .await
        .unwrap();
    assert_eq!(draft_ravi.success_likelihood(), Likelihood::High);

    let ravi_phone = PhoneNumber::parse("+46709990181").unwrap();
    let ravi_sms1 = svc.process_message(&ravi_phone, ravi_raw).await.unwrap();
    assert!(
        ravi_sms1
            .as_str()
            .contains("Draft feasibility (if accepted): HIGH")
    );
    assert!(ravi_sms1.as_str().contains("not yet a commitment"));
    assert!(!ravi_sms1.as_str().contains("Reply YES to track"));

    let premature_yes = svc.process_message(&ravi_phone, "YES").await.unwrap();
    assert!(!premature_yes.as_str().contains("Tracked as C-"));

    let ravi_confirmed = svc
        .process_message(
            &ravi_phone,
            "Ravi confirmed yes — he agreed to send the revised Meridian quote by Wednesday, November 5.",
        )
        .await
        .unwrap();
    assert!(ravi_confirmed.as_str().contains("Reply YES to track"));
    let ravi_locked = svc.process_message(&ravi_phone, "YES").await.unwrap();
    assert!(ravi_locked.as_str().contains("Tracked as C-"));
}

#[tokio::test]
async fn v2_feasibility_model_gates_tom_nod_across_sms_and_http() {
    use pledge_domain::{Likelihood, ProposalText};

    let svc = AppService::new(
        Arc::new(AlwaysHighFeasibilityV2Model),
        Arc::new(JsonFileStore::in_memory()),
        Arc::new(StdoutTransport),
    );

    let tom_raw = "Proposed commitment: Owner: Tom (IT support lead). Deliverable: Meeting notes from the vendor security review, emailed to all attendees. Deadline: Tuesday, March 3. Context: The meeting organizer asked Tom at the end of the call: 'Tom, can you send out the notes by Tuesday?' Tom nodded and left the call without saying yes or no.";
    let tom_prop = ProposalText::parse(tom_raw).unwrap();
    assert_eq!(
        svc.forecast_direct(None, &tom_prop)
            .await
            .unwrap()
            .success_likelihood(),
        Likelihood::OutOfScope
    );

    let tom_phone = PhoneNumber::parse("+46709990183").unwrap();
    let tom_sms1 = svc.process_message(&tom_phone, tom_raw).await.unwrap();
    assert!(
        tom_sms1
            .as_str()
            .contains("Draft feasibility (if accepted): HIGH")
    );
    assert!(tom_sms1.as_str().contains("nod"));
    assert!(!tom_sms1.as_str().contains("Reply YES to track"));

    let tom_premature_yes = svc.process_message(&tom_phone, "YES").await.unwrap();
    assert!(!tom_premature_yes.as_str().contains("Tracked as C-"));

    let tom_confirmed = svc
        .process_message(
            &tom_phone,
            "Tom confirmed he accepts sending the notes by Tuesday.",
        )
        .await
        .unwrap();
    assert!(tom_confirmed.as_str().contains("Reply YES to track"));
    let tom_locked = svc.process_message(&tom_phone, "YES").await.unwrap();
    assert!(tom_locked.as_str().contains("Tracked as C-"));

    let app = http::router(svc);
    let body_json = serde_json::json!({ "proposal": tom_raw }).to_string();

    let commit_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/forecast")
                .header("content-type", "application/json")
                .body(Body::from(body_json.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(commit_resp.status(), StatusCode::OK);
    let commit_bytes = commit_resp.into_body().collect().await.unwrap().to_bytes();
    let commit_fc =
        Forecast::parse_and_validate(std::str::from_utf8(&commit_bytes).unwrap()).unwrap();
    assert_eq!(commit_fc.success_likelihood(), Likelihood::OutOfScope);

    let draft_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/draft-feasibility")
                .header("content-type", "application/json")
                .body(Body::from(body_json))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(draft_resp.status(), StatusCode::OK);
    let draft_bytes = draft_resp.into_body().collect().await.unwrap().to_bytes();
    let draft_fc =
        Forecast::parse_and_validate(std::str::from_utf8(&draft_bytes).unwrap()).unwrap();
    assert_eq!(draft_fc.success_likelihood(), Likelihood::High);
}

#[tokio::test]
async fn v2_feasibility_model_gates_bare_request_and_negated_acceptance_while_allowing_promise() {
    use pledge_domain::{Likelihood, ProposalText};

    let svc = AppService::new(
        Arc::new(AlwaysHighFeasibilityV2Model),
        Arc::new(JsonFileStore::in_memory()),
        Arc::new(StdoutTransport),
    );

    // 1. Ordinary request: "Can you send the quote by Friday?" -> gated!
    let req_text = "Can you send the quote by Friday?";
    let req_prop = ProposalText::parse(req_text).unwrap();
    assert_eq!(
        svc.forecast_direct(None, &req_prop)
            .await
            .unwrap()
            .success_likelihood(),
        Likelihood::OutOfScope
    );
    let phone_req = PhoneNumber::parse("+46709990201").unwrap();
    let sms_req = svc.process_message(&phone_req, req_text).await.unwrap();
    assert!(sms_req.as_str().contains("Draft feasibility (if accepted)"));
    assert!(!sms_req.as_str().contains("Reply YES to track"));
    let premature = svc.process_message(&phone_req, "YES").await.unwrap();
    assert!(!premature.as_str().contains("Tracked as C-"));

    // 2. Negated acceptance: "Owner: Ravi has not accepted the task" -> gated!
    let neg_text = "Owner: Ravi has not accepted the task to send the quote by Friday.";
    let neg_prop = ProposalText::parse(neg_text).unwrap();
    assert_eq!(
        svc.forecast_direct(None, &neg_prop)
            .await
            .unwrap()
            .success_likelihood(),
        Likelihood::OutOfScope
    );
    let phone_neg = PhoneNumber::parse("+46709990202").unwrap();
    let sms_neg = svc.process_message(&phone_neg, neg_text).await.unwrap();
    assert!(sms_neg.as_str().contains("not yet a commitment"));
    assert!(!sms_neg.as_str().contains("Reply YES to track"));

    // 3. Positive first-person promise: "I’ll send the quote by Friday" -> forecasts & locks!
    let pos_text = "I’ll send the quote by Friday.";
    let pos_prop = ProposalText::parse(pos_text).unwrap();
    assert_eq!(
        svc.forecast_direct(None, &pos_prop)
            .await
            .unwrap()
            .success_likelihood(),
        Likelihood::High
    );
    let phone_pos = PhoneNumber::parse("+46709990203").unwrap();
    let sms_pos = svc.process_message(&phone_pos, pos_text).await.unwrap();
    assert!(sms_pos.as_str().contains("Reply YES to track"));
    let locked = svc.process_message(&phone_pos, "YES").await.unwrap();
    assert!(locked.as_str().contains("Tracked as C-"));
}

proptest! {
    #[test]
    fn sms_session_state_machine_never_panics_on_arbitrary_sequences(
        messages in proptest::collection::vec(
            prop_oneof![
                Just("YES".to_string()),
                Just("KEEP".to_string()),
                Just("1".to_string()),
                Just("2".to_string()),
                Just("3".to_string()),
                Just("ADJUST".to_string()),
                Just("NO".to_string()),
                Just("STATUS".to_string()),
                Just("HELP".to_string()),
                Just("   ".to_string()),
                Just("DONE C-9999".to_string()),
                Just("LATE C-9999 vendor slipped".to_string()),
                Just("Kenneth will email the revised quote by Friday.".to_string()),
                ".{0,60}",
            ],
            1..12
        )
    ) {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let svc = test_service();
            let phone = PhoneNumber::parse("+46701234567").unwrap();
            for msg in messages {
                let reply = svc.process_message(&phone, &msg).await.unwrap();
                prop_assert!(!reply.as_str().is_empty());
            }
            Ok(())
        })?;
    }
}

#[tokio::test]
async fn date_offers_stay_with_their_thread_and_need_a_separate_lock() {
    let svc = test_service();
    let phone = PhoneNumber::parse("+46705550114").unwrap();
    let first = svc
        .process_message(&phone, "Email the quote to Acme")
        .await
        .unwrap();
    let second = svc
        .process_message(&phone, "NEW: Migrate the warehouse to Atlas")
        .await
        .unwrap();
    assert!(second.as_str().contains("Parked Acme"));
    let resumed = svc.process_message(&phone, "back to Acme").await.unwrap();
    assert!(resumed.as_str().ends_with(first.as_str()));
    let forecast = svc.process_message(&phone, "yes").await.unwrap();
    assert!(!forecast.as_str().contains("Tracked as"));
    assert!(forecast.as_str().contains("YES"));
    assert!(
        svc.process_message(&phone, "YES")
            .await
            .unwrap()
            .as_str()
            .contains("Tracked as")
    );
    assert!(
        svc.process_message(&phone, "back to Atlas")
            .await
            .unwrap()
            .as_str()
            .contains("put you down")
    );
}

#[test]
fn acknowledgement_and_tentative_intent_are_unconfirmed() {
    for text in [
        "Yes, I received the request.",
        "I’ll try to send the quote by Friday.",
        "I will not send the quote by Friday.",
    ] {
        let proposal = pledge_domain::ProposalText::parse(text).unwrap();
        assert!(!pledge_domain::AcceptanceEvidence::evaluate(&proposal).is_confirmed());
    }
}

#[tokio::test]
async fn self_and_date_offer_accepts_bare_date_override_in_one_turn_and_gates_teammates() {
    let store = Arc::new(pledge_store::TursoStore::in_memory().await.unwrap());
    let svc = AppService::new(
        Arc::new(HeuristicMockClient),
        store,
        Arc::new(StdoutTransport),
    );
    let kenneth = PhoneNumber::parse("+46705550201").unwrap();
    let sara = PhoneNumber::parse("+46705550202").unwrap();

    let created = svc
        .process_message(&kenneth, "CREATE Demo Co | Kenneth")
        .await
        .unwrap();
    let org_id = created
        .as_str()
        .split_whitespace()
        .find(|tok| tok.starts_with("ORG-"))
        .unwrap()
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '-')
        .to_string();
    let _ = svc
        .process_message(&sara, &format!("JOIN {org_id} Sara"))
        .await
        .unwrap();

    // Path A (stage demo): "Email the quote to Acme" -> bare "Thursday" forecasts in 1 turn!
    let offer_reply = svc
        .process_message(&kenneth, "Email the quote to Acme")
        .await
        .unwrap();
    assert!(offer_reply.as_str().contains("Can I put you down"));
    assert!(offer_reply.as_str().contains("like Sara"));

    let thursday_forecast = svc.process_message(&kenneth, "Thursday").await.unwrap();
    assert!(
        thursday_forecast.as_str().contains("YES to track it as-is"),
        "expected immediate forecast confirmation prompt on bare date override, got: {thursday_forecast}"
    );
    assert!(
        !thursday_forecast
            .as_str()
            .contains("Are you taking this one on?")
    );

    let locked = svc.process_message(&kenneth, "YES").await.unwrap();
    assert!(locked.as_str().contains("Tracked as C-"));

    // Path B (negative / safety check): naming teammate "Sara by Thursday" must NOT assume self-ownership
    let offer2 = svc
        .process_message(&kenneth, "Email the revised MSA to Nordea")
        .await
        .unwrap();
    assert!(offer2.as_str().contains("Can I put you down"));

    let sara_reply = svc
        .process_message(&kenneth, "Sara by Thursday")
        .await
        .unwrap();
    assert!(
        !sara_reply.as_str().contains("YES to track it as-is"),
        "naming another person with a date must stay gated until that owner confirms: {sara_reply}"
    );
}

#[derive(Default)]
struct CapturingTransport {
    sent: tokio::sync::Mutex<Vec<pledge_transport::OutboundMessage>>,
}

#[async_trait::async_trait]
impl pledge_transport::Transport for CapturingTransport {
    fn transport_name(&self) -> &'static str {
        "capturing-test-transport"
    }

    async fn send(
        &self,
        msg: pledge_transport::OutboundMessage,
    ) -> Result<pledge_transport::MessageReceipt, pledge_transport::TransportError> {
        self.sent.lock().await.push(msg);
        Ok(pledge_transport::MessageReceipt {
            provider_message_id: pledge_domain::ProviderMessageId::parse("msg-test-2fa").unwrap(),
        })
    }
}

struct StubWorldKnowledge;

#[async_trait::async_trait]
impl pledge_inference::WorldKnowledgeClient for StubWorldKnowledge {
    fn provider_summary(&self) -> String {
        "Tavily+Gemini-4".to_string()
    }

    async fn answer_sms(&self, query: &pledge_domain::SearchQuery) -> pledge_domain::SmsBody {
        let q = query.as_str().to_ascii_lowercase();
        let text = if q.contains("botsw") {
            "Gaborone is the capital and largest city of Botswana."
        } else if q.contains("ikea") {
            "IKEA is a multinational home-furnishings retailer founded in Sweden in 1943."
        } else {
            "Grounded lookup complete."
        };
        pledge_domain::SmsBody::parse(text).unwrap()
    }
}

async fn post_json_status(app: &axum::Router, uri: &str, body: &str) -> StatusCode {
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
}

async fn get_status(app: &axum::Router, uri: &str) -> StatusCode {
    app.clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn vonage_two_factor_flow_enforces_trigger_delivery_verification_and_access_gate() {
    let store = Arc::new(pledge_store::TursoStore::in_memory().await.unwrap());
    let transport = Arc::new(CapturingTransport::default());
    let svc = AppService::new(Arc::new(HeuristicMockClient), store, transport.clone());
    let org = svc
        .create_organisation(pledge_domain::OrgName::parse("Vault Sec").unwrap())
        .await
        .unwrap();
    let app = http::router(svc);
    let phone = "+46709998877";

    // Negative: unknown org returns 404
    assert_eq!(
        post_json_status(
            &app,
            "/api/v1/orgs/ORG-NOPE/2fa/start",
            r#"{"phone":"+46709998877","display_name":"Alice"}"#,
        )
        .await,
        StatusCode::NOT_FOUND
    );

    // 1. Trigger + 2. Delivery: start 2FA challenge -> 202 Accepted and outbound OTP delivered
    assert_eq!(
        post_json_status(
            &app,
            &format!("/api/v1/orgs/{}/2fa/start", org.id),
            r#"{"phone":"+46709998877","display_name":"Alice"}"#,
        )
        .await,
        StatusCode::ACCEPTED
    );

    let delivered_sms = {
        let guard = transport.sent.lock().await;
        assert_eq!(guard.len(), 1);
        guard[0].body.as_str().to_string()
    };
    let otp = delivered_sms
        .split_whitespace()
        .map(|tok| tok.trim_matches(|c: char| !c.is_ascii_digit()))
        .find(|tok| tok.len() == 6)
        .expect("6-digit OTP present in delivered message")
        .to_string();

    // Negative: unverified user is blocked from org view (with ?phone=...) and CLI chat (403 Forbidden)
    let view_uri = format!("/api/v1/orgs/{}/view?phone=46709998877", org.id);
    let chat_payload = format!(r#"{{"phone":"{phone}","text":"What is cooking?"}}"#);
    assert_eq!(get_status(&app, &view_uri).await, StatusCode::FORBIDDEN);
    assert_eq!(
        post_json_status(&app, "/api/v1/chat", &chat_payload).await,
        StatusCode::FORBIDDEN
    );

    // Negative: malformed OTP -> 400 Bad Request; wrong 6-digit OTP -> 401 Unauthorized
    let verify_uri = format!("/api/v1/orgs/{}/2fa/verify", org.id);
    assert_eq!(
        post_json_status(
            &app,
            &verify_uri,
            &format!(r#"{{"phone":"{phone}","code":"12ab"}}"#),
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    let wrong_code = if otp == "000000" { "999999" } else { "000000" };
    assert_eq!(
        post_json_status(
            &app,
            &verify_uri,
            &format!(r#"{{"phone":"{phone}","code":"{wrong_code}"}}"#),
        )
        .await,
        StatusCode::UNAUTHORIZED
    );

    // 3. Verification + 4. Result: valid OTP -> 200 OK (Access Granted)
    assert_eq!(
        post_json_status(
            &app,
            &verify_uri,
            &format!(r#"{{"phone":"{phone}","code":"{otp}"}}"#),
        )
        .await,
        StatusCode::OK
    );

    // Protected org view and CLI chat now succeed with 200 OK!
    assert_eq!(get_status(&app, &view_uri).await, StatusCode::OK);
    assert_eq!(
        post_json_status(&app, "/api/v1/chat", &chat_payload).await,
        StatusCode::OK
    );
}

#[tokio::test]
async fn open_world_sms_queries_answer_via_tavily_and_preserve_active_commitment_draft() {
    let store = Arc::new(pledge_store::TursoStore::in_memory().await.unwrap());
    let svc = AppService::new(
        Arc::new(HeuristicMockClient),
        store,
        Arc::new(StdoutTransport),
    )
    .with_world_knowledge(Arc::new(StubWorldKnowledge));

    let phone = PhoneNumber::parse("+46708887766").unwrap();

    // 1. Start an incomplete commitment draft
    let draft_reply = svc
        .process_message(&phone, "Send supplier agreement to customer IKEA")
        .await
        .unwrap();
    assert!(!draft_reply.as_str().is_empty());

    // 2. Curveball open-world lookups mid-thread must NOT corrupt or overwrite the draft
    let ikea_info = svc
        .process_message(&phone, "Find information about IKEA")
        .await
        .unwrap();
    assert!(ikea_info.as_str().contains("founded in Sweden in 1943"));
    assert!(ikea_info.as_str().contains("draft is still saved"));

    let botswana = svc
        .process_message(&phone, "what is the capital of Botswna")
        .await
        .unwrap();
    assert!(botswana.as_str().contains("Gaborone"));
    assert!(botswana.as_str().contains("draft is still saved"));

    // Verify STATUS still lists the untouched IKEA draft
    let status = svc.process_message(&phone, "STATUS").await.unwrap();
    assert!(status.as_str().contains("IKEA"));

    // 3. Resume the exact saved draft seamlessly and lock it in
    let forecast_reply = svc
        .process_message(
            &phone,
            "Kenneth will send the IKEA supplier agreement by Friday",
        )
        .await
        .unwrap();
    assert!(forecast_reply.as_str().contains("YES to track"));

    let locked = svc.process_message(&phone, "YES").await.unwrap();
    assert!(locked.as_str().contains("Tracked as C-"));
}

#[tokio::test]
async fn returning_after_minutes_or_hours_uses_in_regards_to_instead_of_vague_this() {
    use chrono::{Duration, Utc};
    use pledge_domain::{
        Adjustment, ClarificationRound, DraftOffer, Likelihood, ProposalText, RiskDriver, RiskList,
        Session, SessionState,
    };
    use pledge_store::Store;

    let store = Arc::new(pledge_store::TursoStore::in_memory().await.unwrap());
    let phone = PhoneNumber::parse("+46707776655").unwrap();
    let now = Utc::now();

    // Seed an unfinished Clarifying thread updated 4 minutes ago (>= 90s recency threshold)
    let forecast = Forecast::new(
        Likelihood::OutOfScope,
        RiskList::new(vec![RiskDriver::parse("No due date yet").unwrap()]).unwrap(),
        vec![Adjustment::parse("When is it due?").unwrap()],
    )
    .unwrap();
    let monday = chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
    let mut paused_session = Session::new(phone.clone(), now - Duration::minutes(4));
    paused_session.state = SessionState::Clarifying {
        draft: ProposalText::parse("Send the Oslo Bank contract").unwrap(),
        round: ClarificationRound::FIRST,
        last_forecast: forecast,
        offer: Some(DraftOffer::SelfAndDate(monday)),
    };
    store.save_session(paused_session).await.unwrap();

    let svc = AppService::new(
        Arc::new(HeuristicMockClient),
        store,
        Arc::new(StdoutTransport),
    );

    // User replies "1" (invalid adjustment while clarifying) after 4 minutes ->
    // Pledge re-asks the offer anchored with `In regards to "Send the Oslo Bank contract"` instead of bare `this`!
    let anchored = svc.process_message(&phone, "1").await.unwrap();
    assert!(
        anchored
            .as_str()
            .starts_with("In regards to \"Send the Oslo Bank contract\" —"),
        "expected In regards to anchor after 4-min pause, got: {anchored}"
    );
    assert!(!anchored.as_str().contains("do this"));

    // Immediate next reply (<1s later) does NOT repeat `In regards to`
    let immediate = svc.process_message(&phone, "Thursday").await.unwrap();
    assert!(
        !immediate.as_str().starts_with("In regards to"),
        "immediate turn (<90s) should stay concise without repeating In regards to: {immediate}"
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn two_job_sequence_learning_morning_brief_reminders_and_renegotiation_e2e() {
    use pledge_domain::{
        CheckInStatus, LearningDatasetBundle, MorningBriefBatchReceipt, OutcomeCensoring,
        ReminderBatchReceipt, RevisionStage, SuggestionResolution,
    };

    let store = Arc::new(pledge_store::TursoStore::in_memory().await.unwrap());
    let svc = AppService::new(
        Arc::new(HeuristicMockClient),
        store,
        Arc::new(StdoutTransport),
    );
    let kenneth = PhoneNumber::parse("+46708880001").unwrap();
    let sara = PhoneNumber::parse("+46708880002").unwrap();

    // 1. Multi-user organisation setup
    let created = svc
        .process_message(&kenneth, "CREATE Nordic Labs | Kenneth")
        .await
        .unwrap();
    let org_id = created
        .as_str()
        .split_whitespace()
        .find(|tok| tok.starts_with("ORG-"))
        .unwrap()
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '-')
        .to_string();
    let _ = svc
        .process_message(&sara, &format!("JOIN {org_id} Sara"))
        .await
        .unwrap();

    // 2. Job 1 + Pre-commit steering sequence:
    //    Kenneth texts "Email the external vendor quote to Acme" -> Monday offered -> replies "tomorrow" (DateOverridden) ->
    //    steers with adjustment "1" -> locks with YES!
    let _ = svc
        .process_message(&kenneth, "Email the external vendor quote to Acme")
        .await
        .unwrap();
    let _ = svc.process_message(&kenneth, "tomorrow").await.unwrap();
    let _ = svc.process_message(&kenneth, "1").await.unwrap();
    let locked = svc.process_message(&kenneth, "YES").await.unwrap();
    let cid = locked
        .as_str()
        .split_whitespace()
        .find(|tok| tok.starts_with("C-"))
        .unwrap()
        .to_string();

    // Sara also locks an open commitment due today (remains unanswered at export time)
    let _ = svc
        .process_message(&sara, "I will send the security checklist today")
        .await
        .unwrap();
    let sara_locked = svc.process_message(&sara, "YES").await.unwrap();
    assert!(sara_locked.as_str().contains("Tracked as C-"));

    // 3. Dispatch Morning Brief & Upcoming Reminders via HTTP API (plus negative horizon test)
    let app = http::router(svc.clone());

    let bad_rem = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orgs/{org_id}/reminders"))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"horizon_days":0}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_rem.status(), StatusCode::BAD_REQUEST);

    let brief_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orgs/{org_id}/morning-brief"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(brief_resp.status(), StatusCode::OK);
    let brief_bytes = brief_resp.into_body().collect().await.unwrap().to_bytes();
    let brief_receipt: MorningBriefBatchReceipt = serde_json::from_slice(&brief_bytes).unwrap();
    assert_eq!(brief_receipt.sent.len(), 2);

    // Duplicate morning brief on the same day is skipped idempotently
    let brief_dup = svc
        .dispatch_org_morning_brief(
            &pledge_domain::OrgId::parse(&org_id).unwrap(),
            chrono::Utc::now(),
        )
        .await
        .unwrap();
    assert_eq!(brief_dup.sent.len(), 0);
    assert_eq!(brief_dup.skipped_already_sent_today, 2);

    let rem_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/orgs/{org_id}/reminders"))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"horizon_days":7}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rem_resp.status(), StatusCode::OK);
    let rem_bytes = rem_resp.into_body().collect().await.unwrap().to_bytes();
    let rem_receipt: ReminderBatchReceipt = serde_json::from_slice(&rem_bytes).unwrap();
    assert_eq!(rem_receipt.sent_check_ins.len(), 2);

    // 4. Post-commit renegotiation ("do you need more time?") followed by DONE:
    //    Original promise stays immutable, renegotiation_count increments, and LearningTrace
    //    records delivered_after_renegotiation=true & delivered_as_promised=false!
    let extended = svc
        .process_message(&kenneth, &format!("EXTEND {cid} in 5 days vendor delayed"))
        .await
        .unwrap();
    assert!(extended.as_str().contains("original promise preserved"));

    let _ = svc
        .process_message(&kenneth, &format!("DONE {cid}"))
        .await
        .unwrap();

    // Negative check on fixed regulatory cutoff: EXTEND past fixed date is refused!
    let _ = svc
        .process_message(
            &kenneth,
            "I will submit the regulatory audit filing by 2026-12-01 (fixed portal closes).",
        )
        .await
        .unwrap();
    let fixed_locked = svc.process_message(&kenneth, "YES").await.unwrap();
    let fixed_id = fixed_locked
        .as_str()
        .split_whitespace()
        .find(|tok| tok.starts_with("C-"))
        .unwrap()
        .to_string();
    let refused = svc
        .process_message(&kenneth, &format!("EXTEND {fixed_id} 2026-12-20"))
        .await
        .unwrap();
    assert!(refused.as_str().contains("fixed cutoff"));

    // Remind the newly locked fixed commitment (skipping Sara's already-reminded commitment) and confirm ON TRACK
    let rem_second = svc
        .dispatch_due_soon_reminders(
            &pledge_domain::OrgId::parse(&org_id).unwrap(),
            pledge_domain::LookaheadHorizon::from_days(7).unwrap(),
            chrono::Utc::now(),
        )
        .await
        .unwrap();
    assert_eq!(rem_second.sent_check_ins.len(), 1);
    assert_eq!(rem_second.skipped_already_reminded_today, 1);

    let on_track = svc
        .process_message(&kenneth, &format!("ON TRACK {fixed_id}"))
        .await
        .unwrap();
    assert!(on_track.as_str().contains("keeping"));

    // 5. Inspect `/api/v1/learning-dataset` for uncorrupted Job 1 + Job 2 data
    let ds_resp = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/learning-dataset")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ds_resp.status(), StatusCode::OK);
    let ds_bytes = ds_resp.into_body().collect().await.unwrap().to_bytes();
    let bundle: LearningDatasetBundle = serde_json::from_slice(&ds_bytes).unwrap();

    // Only Kenneth's closed commitment appears in commitment_traces; Sara's + fixed open stay unanswered!
    assert_eq!(bundle.commitment_traces.len(), 1);
    assert_eq!(bundle.unanswered_open_commitments, 2);
    let trace = &bundle.commitment_traces[0];
    assert_eq!(trace.pre_commit_revisions, 1);
    assert_eq!(trace.renegotiation_count, 1);
    assert!(!trace.delivered_as_promised);
    assert!(trace.delivered_after_renegotiation);

    // Revision chain for `cid` preserves DraftEvaluated (SupersededBeforeCommit) ->
    // AcceptedPromise (SupersededByRenegotiation) -> RenegotiatedAfterCommit (Observable)
    let cid_parsed = pledge_domain::CommitmentId::parse(&cid).unwrap();
    let cid_revs: Vec<_> = bundle
        .revisions
        .iter()
        .filter(|r| r.commitment_id.as_ref() == Some(&cid_parsed))
        .collect();
    assert_eq!(cid_revs.len(), 3);
    assert_eq!(cid_revs[0].stage, RevisionStage::DraftEvaluated);
    assert_eq!(
        cid_revs[0].censoring,
        OutcomeCensoring::SupersededBeforeCommit
    );
    assert_eq!(cid_revs[1].stage, RevisionStage::AcceptedPromise);
    assert_eq!(
        cid_revs[1].censoring,
        OutcomeCensoring::SupersededByRenegotiation
    );
    assert_eq!(cid_revs[2].stage, RevisionStage::RenegotiatedAfterCommit);
    assert_eq!(cid_revs[2].censoring, OutcomeCensoring::Observable);

    // Job-1 suggestion feedback captured both DateOverridden ("tomorrow") and SelectedAdjustmentOption ("1")
    assert!(
        bundle
            .suggestion_feedback
            .iter()
            .any(|f| matches!(f.resolution, SuggestionResolution::DateOverridden { .. }))
    );
    assert!(bundle.suggestion_feedback.iter().any(|f| matches!(
        f.resolution,
        SuggestionResolution::SelectedAdjustmentOption { .. }
    )));

    // Check-in statuses: first reminder resolved to RequestedMoreTime, fixed reminder to ConfirmedOnTrack,
    // and Sara's unanswered reminder remains strictly Unanswered!
    assert!(
        bundle
            .check_ins
            .iter()
            .any(|c| c.status == CheckInStatus::RequestedMoreTime)
    );
    assert!(
        bundle
            .check_ins
            .iter()
            .any(|c| c.status == CheckInStatus::ConfirmedOnTrack)
    );
    assert!(
        bundle
            .check_ins
            .iter()
            .any(|c| c.status == CheckInStatus::Unanswered)
    );
}

#[tokio::test]
async fn acme_ab_kenneth_to_hans_handoff_adjust_world_query_and_brief_rehearsal() {
    let store = Arc::new(pledge_store::TursoStore::in_memory().await.unwrap());
    let transport = Arc::new(CapturingTransport::default());
    let svc = AppService::new(Arc::new(HeuristicMockClient), store, transport.clone())
        .with_world_knowledge(Arc::new(StubWorldKnowledge));

    let kenneth = PhoneNumber::parse("+46706460992").unwrap();
    let hans = PhoneNumber::parse("+46732346000").unwrap();

    // 1. Create Acme AB + enroll Kenneth & Hans (with 2FA for Hans)
    let org = svc
        .create_organisation(pledge_domain::OrgName::parse("Acme AB").unwrap())
        .await
        .unwrap();
    svc.enroll_user(
        &org.id,
        kenneth.clone(),
        pledge_domain::DisplayName::parse("Kenneth").unwrap(),
        true,
    )
    .await
    .unwrap();

    let _challenge = svc
        .start_two_factor(
            &org.id,
            hans.clone(),
            pledge_domain::DisplayName::parse("Hans").unwrap(),
        )
        .await
        .unwrap();
    let otp = {
        let guard = transport.sent.lock().await;
        guard[0]
            .body
            .as_str()
            .split_whitespace()
            .map(|t| t.trim_matches(|c: char| !c.is_ascii_digit()))
            .find(|t| t.len() == 6)
            .unwrap()
            .to_string()
    };
    let otp_reply = svc.process_message(&hans, &otp).await.unwrap();
    assert!(otp_reply.as_str().contains("2FA verified"));

    // 2. Kenneth starts a commitment and assigns Hans by Friday -> Hans is notified & seeded!
    let k1 = svc
        .process_message(&kenneth, "Send supplier security contract to customer IKEA")
        .await
        .unwrap();
    assert!(k1.as_str().contains("like Hans"));

    let k2 = svc
        .process_message(&kenneth, "Hans by Friday")
        .await
        .unwrap();
    assert!(k2.as_str().contains("Sent to Hans"));

    {
        let guard = transport.sent.lock().await;
        assert!(
            guard.iter().any(
                |m| m.to == hans && m.body.as_str().contains("Heads up from Kenneth (Acme AB)")
            ),
            "expected outbound WhatsApp/SMS notification to Hans"
        );
    }

    // 3. Hans asks a random curveball question FIRST -> answered without losing the handed-off draft!
    let hans_q = svc
        .process_message(&hans, "what is the capital of Botswna")
        .await
        .unwrap();
    assert!(hans_q.as_str().contains("Gaborone"));
    assert!(hans_q.as_str().contains("draft is still saved"));

    // 4. Hans adjusts ("1") and locks ("YES")
    let hans_adj = svc.process_message(&hans, "1").await.unwrap();
    assert!(hans_adj.as_str().contains("YES to track"));
    let hans_locked = svc.process_message(&hans, "YES").await.unwrap();
    assert!(hans_locked.as_str().contains("Tracked as C-"));

    // 5. Agent dispatches proactive Morning Brief to both Kenneth and Hans
    let brief_receipt = svc
        .dispatch_org_morning_brief(&org.id, chrono::Utc::now())
        .await
        .unwrap();
    assert_eq!(brief_receipt.sent.len(), 2);
}
