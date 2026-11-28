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
    assert!(t1.as_str().contains("Oslo Bank confirms OK"));
    assert!(t1.as_str().contains("you or someone else"));
    assert!(t1.as_str().contains("or another date"));
    assert!(!t1.as_str().contains("step 1/3"));
    assert!(!t1.as_str().contains("deliverable"));

    // Replying YES while still clarifying does NOT track an incomplete commitment
    let premature_yes = svc.process_message(&phone, "YES").await.unwrap();
    assert!(premature_yes.as_str().contains("you or someone else"));

    // Turn 2: supplies owner -> asks ONLY for the due date with concrete suggestions
    let t2 = svc
        .process_message(
            &phone,
            "Hans owns it. Oslo need to confirm that they received it",
        )
        .await
        .unwrap();
    assert!(t2.as_str().contains("When should it be done by"));
    assert!(t2.as_str().contains("or another date"));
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
    assert!(next_t1.as_str().contains("Nordea confirms OK"));
    assert!(next_t1.as_str().contains("you, Hans, or someone else"));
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
    let stale_session = Session {
        phone: phone.clone(),
        state: SessionState::Clarifying {
            draft: ProposalText::parse("Send a contract for system 47111 to customer Oslo Bank")
                .unwrap(),
            round: ClarificationRound::FIRST,
            last_forecast: old_forecast,
        },
        parked_topics: Vec::new(),
        updated_at: Utc::now() - Duration::minutes(20),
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
    assert!(t1.as_str().contains("Oslo Bank confirms OK"));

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
    assert!(t2.as_str().contains("Nordea confirms OK"));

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
    assert!(t1.as_str().contains("you, Kenneth, or someone else"));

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
