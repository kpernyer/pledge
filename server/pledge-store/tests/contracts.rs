use chrono::Utc;
use pledge_domain::{
    CommitmentId, CommitmentRecord, HistoryLimit, Likelihood, OutcomeStatus, PhoneNumber,
    ProposalText,
};
use pledge_store::{JsonFileStore, Store, StoreError};

#[tokio::test]
async fn saves_and_closes_commitments_respecting_history_limit() {
    let store = JsonFileStore::in_memory();
    let phone = PhoneNumber::parse("+46701234567").unwrap();
    let id = CommitmentId::generate();

    store
        .save_commitment(CommitmentRecord {
            id: id.clone(),
            owner_phone: phone.clone(),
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
            owner_phone: alice,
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
