use chrono::Utc;
use pledge_domain::{
    CommitmentId, CommitmentRecord, DisplayName, HistoryLimit, Likelihood, OrgId, OrgName,
    Organisation, OutcomeStatus, PhoneNumber, ProposalText, ProviderMessageId, Session, User,
    UserId,
};
use pledge_store::{JsonFileStore, Store, StoreError, TursoStore};

#[tokio::test]
async fn saves_and_closes_commitments_respecting_history_limit() {
    let store = JsonFileStore::in_memory();
    let phone = PhoneNumber::parse("+46701234567").unwrap();
    let id = CommitmentId::generate();

    store
        .save_commitment(CommitmentRecord::new_open(
            id.clone(),
            phone.clone(),
            ProposalText::parse("Send notes by Friday").unwrap(),
            Likelihood::High,
            Utc::now(),
        ))
        .await
        .unwrap();

    assert_eq!(store.list_open_commitments(&phone).await.unwrap().len(), 1);
    assert!(
        store
            .list_recent_outcomes(&phone, HistoryLimit::MAX)
            .await
            .unwrap()
            .is_empty()
    );

    store
        .record_outcome(&phone, &id, OutcomeStatus::DeliveredOnTime)
        .await
        .unwrap();

    assert!(
        store
            .list_open_commitments(&phone)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store
            .list_recent_outcomes(&phone, HistoryLimit::MAX)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn negative_record_outcome_rejects_unknown_id_and_wrong_owner() {
    let store = JsonFileStore::in_memory();
    let alice = PhoneNumber::parse("+46701111111").unwrap();
    let bob = PhoneNumber::parse("+46702222222").unwrap();
    let id = CommitmentId::parse("C-ABCD").unwrap();

    // Missing ID returns StoreError::NotFound
    let err = store
        .record_outcome(&alice, &id, OutcomeStatus::DeliveredOnTime)
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::NotFound(_)));

    // Alice saves commitment; Bob must not be able to close Alice's commitment
    store
        .save_commitment(CommitmentRecord::new_open(
            id.clone(),
            alice,
            ProposalText::parse("Alice sends quote by Friday").unwrap(),
            Likelihood::Medium,
            Utc::now(),
        ))
        .await
        .unwrap();

    let wrong_owner = store
        .record_outcome(&bob, &id, OutcomeStatus::DeliveredOnTime)
        .await
        .unwrap_err();
    assert!(matches!(wrong_owner, StoreError::NotFound(_)));
}

#[tokio::test]
async fn turso_store_persists_sessions_and_commitments_across_reopen() {
    let dir = std::env::temp_dir().join(format!("pledge-turso-test-{}", uuid::Uuid::new_v4()));
    let db_path = dir.join("pledge.db");
    let phone = PhoneNumber::parse("+46701234567").unwrap();
    let id = CommitmentId::parse("C-T101").unwrap();

    {
        let store = TursoStore::open(&db_path).await.unwrap();
        let session = Session::new(phone.clone(), Utc::now());
        store.save_session(session).await.unwrap();

        store
            .save_commitment(CommitmentRecord::new_open(
                id.clone(),
                phone.clone(),
                ProposalText::parse("Hans will send Oslo Bank contract by Nov 30").unwrap(),
                Likelihood::Medium,
                Utc::now(),
            ))
            .await
            .unwrap();
    }

    // Reopen the pure-Rust Turso DB file and verify session + commitment survived
    let reopened = TursoStore::open(&db_path).await.unwrap();
    assert!(reopened.get_session(&phone).await.unwrap().is_some());
    assert_eq!(
        reopened.list_open_commitments(&phone).await.unwrap().len(),
        1
    );

    let closed = reopened
        .record_outcome(&phone, &id, OutcomeStatus::DeliveredOnTime)
        .await
        .unwrap();
    assert!(closed.outcome.is_closed());
    assert!(
        reopened
            .list_open_commitments(&phone)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        reopened
            .list_recent_outcomes(&phone, HistoryLimit::MAX)
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        reopened.list_all_closed_commitments().await.unwrap().len(),
        1
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn turso_store_negative_rejects_unknown_id_and_wrong_owner() {
    let store = TursoStore::in_memory().await.unwrap();
    let alice = PhoneNumber::parse("+46701111111").unwrap();
    let bob = PhoneNumber::parse("+46702222222").unwrap();
    let id = CommitmentId::parse("C-T999").unwrap();

    let err = store
        .record_outcome(&alice, &id, OutcomeStatus::DeliveredOnTime)
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::NotFound(_)));

    store
        .save_commitment(CommitmentRecord::new_open(
            id.clone(),
            alice,
            ProposalText::parse("Alice sends quote by Friday").unwrap(),
            Likelihood::High,
            Utc::now(),
        ))
        .await
        .unwrap();

    let wrong_owner = store
        .record_outcome(&bob, &id, OutcomeStatus::DeliveredOnTime)
        .await
        .unwrap_err();
    assert!(matches!(wrong_owner, StoreError::NotFound(_)));
}

#[tokio::test]
async fn turso_store_organisations_users_and_message_idempotency() {
    let store = TursoStore::in_memory().await.unwrap();
    let org = Organisation {
        id: OrgId::parse("ORG-ACME").unwrap(),
        name: OrgName::parse("Acme Nordic").unwrap(),
        created_at: Utc::now(),
    };
    store.create_org(org.clone()).await.unwrap();
    assert_eq!(store.get_org(&org.id).await.unwrap(), Some(org.clone()));

    let p1 = PhoneNumber::parse("+46701111111").unwrap();
    let p2 = PhoneNumber::parse("+46702222222").unwrap();
    let u1 = User {
        id: UserId::generate(),
        org_id: org.id.clone(),
        phone: p1.clone(),
        display_name: DisplayName::parse("Kenneth").unwrap(),
        verified_at: Some(Utc::now()),
        opted_out: false,
        created_at: Utc::now(),
    };
    let u2 = User {
        id: UserId::generate(),
        org_id: org.id.clone(),
        phone: p2.clone(),
        display_name: DisplayName::parse("Hans").unwrap(),
        verified_at: Some(Utc::now()),
        opted_out: false,
        created_at: Utc::now(),
    };
    store.upsert_user(u1).await.unwrap();
    store.upsert_user(u2).await.unwrap();

    assert_eq!(store.list_org_users(&org.id).await.unwrap().len(), 2);
    assert_eq!(
        store
            .get_user_by_phone(&p1)
            .await
            .unwrap()
            .unwrap()
            .display_name
            .as_str(),
        "Kenneth"
    );

    // Vonage message_uuid idempotency
    let msg_id = ProviderMessageId::parse("vonage-msg-001").unwrap();
    assert!(store.record_message_if_new(&msg_id).await.unwrap());
    assert!(!store.record_message_if_new(&msg_id).await.unwrap());
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn turso_store_normalized_revisions_feedback_checkins_and_due_index() {
    use chrono::NaiveDate;
    use pledge_domain::{
        CheckInId, CheckInKind, CheckInStatus, CommitmentRevision, FeedbackId, Forecast, ModelName,
        OutcomeCensoring, OutreachCheckIn, RevisionId, RevisionIndex, RevisionStage, RiskList,
        SmsBody, SuggestionFeedbackRecord, SuggestionResolution, SuggestionSubject, ThreadId,
    };

    let store = TursoStore::in_memory().await.unwrap();
    let org = Organisation {
        id: OrgId::parse("ORG-TEAM").unwrap(),
        name: OrgName::parse("Team Nordic").unwrap(),
        created_at: Utc::now(),
    };
    store.create_org(org.clone()).await.unwrap();

    let phone = PhoneNumber::parse("+46709998877").unwrap();
    let tid = ThreadId::generate();
    let cid = CommitmentId::parse("C-SEQ1").unwrap();
    let fri = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
    let mon = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();

    // 1. Save sequence: Friday (SupersededBeforeCommit) -> Monday (Observable)
    let fc_low = Forecast::new(Likelihood::Low, RiskList::default(), vec![]).unwrap();
    let fc_high = Forecast::new(Likelihood::High, RiskList::default(), vec![]).unwrap();
    let model = ModelName::parse("Qwen3.5-4B").unwrap();

    store
        .save_commitment_revisions(&[
            CommitmentRevision {
                id: RevisionId::generate(),
                thread_id: tid.clone(),
                commitment_id: Some(cid.clone()),
                org_id: Some(org.id.clone()),
                actor_phone: phone.clone(),
                revision_index: RevisionIndex::FIRST,
                stage: RevisionStage::DraftEvaluated,
                proposal: ProposalText::parse("I will send the quote by Friday").unwrap(),
                window: None,
                due_date: Some(fri),
                has_fixed_deadline: false,
                forecast: fc_low,
                model_version: model.clone(),
                censoring: OutcomeCensoring::SupersededBeforeCommit,
                note: None,
                created_at: Utc::now(),
            },
            CommitmentRevision {
                id: RevisionId::generate(),
                thread_id: tid.clone(),
                commitment_id: Some(cid.clone()),
                org_id: Some(org.id.clone()),
                actor_phone: phone.clone(),
                revision_index: RevisionIndex::new(1).unwrap(),
                stage: RevisionStage::AcceptedPromise,
                proposal: ProposalText::parse("I will send the quote by Monday").unwrap(),
                window: None,
                due_date: Some(mon),
                has_fixed_deadline: false,
                forecast: fc_high,
                model_version: model.clone(),
                censoring: OutcomeCensoring::Observable,
                note: None,
                created_at: Utc::now(),
            },
        ])
        .await
        .unwrap();

    let revs = store.list_commitment_revisions(&cid).await.unwrap();
    assert_eq!(revs.len(), 2);
    assert_eq!(revs[0].censoring, OutcomeCensoring::SupersededBeforeCommit);
    assert_eq!(revs[1].censoring, OutcomeCensoring::Observable);

    // Superseding observable revisions marks Monday as SupersededByRenegotiation
    store.supersede_observable_revisions(&cid).await.unwrap();
    let revs_after = store.list_commitment_revisions(&cid).await.unwrap();
    assert_eq!(
        revs_after[1].censoring,
        OutcomeCensoring::SupersededByRenegotiation
    );

    // 2. Save commitment with effective_due_date and query SQL due-or-overdue index
    let mut rec = CommitmentRecord::new_open(
        cid.clone(),
        phone.clone(),
        ProposalText::parse("I will send the quote by Monday").unwrap(),
        Likelihood::High,
        Utc::now(),
    );
    rec.org_id = Some(org.id.clone());
    rec.initial_due_date = Some(mon);
    rec.effective_due_date = Some(mon);
    store.save_commitment(rec).await.unwrap();

    assert!(
        store
            .list_due_or_overdue_org_commitments(&org.id, fri)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store
            .list_due_or_overdue_org_commitments(&org.id, mon)
            .await
            .unwrap()
            .len(),
        1
    );

    // 3. Suggestion feedback & daily deduplicated check-ins (unanswered stays Unanswered)
    store
        .record_suggestion_feedback(SuggestionFeedbackRecord {
            id: FeedbackId::generate(),
            org_id: Some(org.id.clone()),
            user_id: None,
            phone: phone.clone(),
            thread_id: tid,
            commitment_id: Some(cid.clone()),
            original_draft: ProposalText::parse("Email the quote to Acme").unwrap(),
            subject: SuggestionSubject::SelfAndDate { offered_date: fri },
            resolution: SuggestionResolution::DateOverridden {
                phrase: ProposalText::parse("Monday").unwrap(),
                resolved_due_date: Some(mon),
            },
            recorded_at: Utc::now(),
        })
        .await
        .unwrap();
    assert_eq!(
        store
            .list_suggestion_feedback(Some(&org.id))
            .await
            .unwrap()
            .len(),
        1
    );

    let chk = OutreachCheckIn {
        id: CheckInId::generate(),
        org_id: Some(org.id.clone()),
        user_id: None,
        recipient_phone: phone.clone(),
        commitment_id: Some(cid.clone()),
        kind: CheckInKind::UpcomingReminder,
        local_date: mon,
        sent_body: SmsBody::parse("Coming up today — C-SEQ1").unwrap(),
        status: CheckInStatus::Unanswered,
        sent_at: Utc::now(),
        responded_at: None,
    };
    assert!(store.record_check_in_if_new(chk.clone()).await.unwrap());
    assert!(!store.record_check_in_if_new(chk).await.unwrap());

    let resolved_cnt = store
        .resolve_open_check_ins(
            &phone,
            Some(&cid),
            CheckInStatus::ConfirmedOnTrack,
            Utc::now(),
        )
        .await
        .unwrap();
    assert_eq!(resolved_cnt, 1);
}
