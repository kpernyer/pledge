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
        .save_commitment(CommitmentRecord {
            id: id.clone(),
            org_id: None,
            owner_phone: phone.clone(),
            responsible: None,
            counterparty: None,
            logged_by: None,
            proposal: ProposalText::parse("Send notes by Friday").unwrap(),
            predicted_likelihood: Likelihood::High,
            created_at: Utc::now(),
            observed_at: None,
            outcome: OutcomeStatus::Open,
        })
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
        .save_commitment(CommitmentRecord {
            id: id.clone(),
            org_id: None,
            owner_phone: alice,
            responsible: None,
            counterparty: None,
            logged_by: None,
            proposal: ProposalText::parse("Alice sends quote by Friday").unwrap(),
            predicted_likelihood: Likelihood::Medium,
            created_at: Utc::now(),
            observed_at: None,
            outcome: OutcomeStatus::Open,
        })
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
            .save_commitment(CommitmentRecord {
                id: id.clone(),
                org_id: None,
                owner_phone: phone.clone(),
                responsible: None,
                counterparty: None,
                logged_by: None,
                proposal: ProposalText::parse("Hans will send Oslo Bank contract by Nov 30")
                    .unwrap(),
                predicted_likelihood: Likelihood::Medium,
                created_at: Utc::now(),
                observed_at: None,
                outcome: OutcomeStatus::Open,
            })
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
        .save_commitment(CommitmentRecord {
            id: id.clone(),
            org_id: None,
            owner_phone: alice,
            responsible: None,
            counterparty: None,
            logged_by: None,
            proposal: ProposalText::parse("Alice sends quote by Friday").unwrap(),
            predicted_likelihood: Likelihood::High,
            created_at: Utc::now(),
            observed_at: None,
            outcome: OutcomeStatus::Open,
        })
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
