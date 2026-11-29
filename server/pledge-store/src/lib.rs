pub mod turso_store;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use pledge_domain::{
    CheckInStatus, CommitmentId, CommitmentRecord, CommitmentRevision, HistoryLimit, OrgId,
    Organisation, OutcomeCensoring, OutcomeStatus, OutreachCheckIn, PhoneNumber, ProviderMessageId,
    Session, SuggestionFeedbackRecord, User,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::RwLock;

pub use turso_store::TursoStore;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("storage I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("storage serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("turso database error: {0}")]
    Database(#[from] turso::Error),
    #[error("commitment {0} not found")]
    NotFound(CommitmentId),
}

/// Persistence interface for organisations, users, multi-threaded SMS sessions, idempotency,
/// sequence-preserving commitment revisions, structured suggestion feedback, and proactive check-ins.
#[async_trait]
pub trait Store: Send + Sync {
    async fn create_org(&self, org: Organisation) -> Result<(), StoreError>;
    async fn get_org(&self, id: &OrgId) -> Result<Option<Organisation>, StoreError>;
    async fn upsert_user(&self, user: User) -> Result<(), StoreError>;
    async fn get_user_by_phone(&self, phone: &PhoneNumber) -> Result<Option<User>, StoreError>;
    async fn list_org_users(&self, org_id: &OrgId) -> Result<Vec<User>, StoreError>;

    /// Records a provider `message_uuid` if unseen; returns `true` if new, `false` if duplicate.
    async fn record_message_if_new(
        &self,
        message_uuid: &ProviderMessageId,
    ) -> Result<bool, StoreError>;

    async fn get_session(&self, phone: &PhoneNumber) -> Result<Option<Session>, StoreError>;
    async fn save_session(&self, session: Session) -> Result<(), StoreError>;

    async fn save_commitment(&self, record: CommitmentRecord) -> Result<(), StoreError>;
    async fn get_commitment(
        &self,
        id: &CommitmentId,
    ) -> Result<Option<CommitmentRecord>, StoreError>;
    async fn list_recent_outcomes(
        &self,
        phone: &PhoneNumber,
        limit: HistoryLimit,
    ) -> Result<Vec<CommitmentRecord>, StoreError>;
    async fn list_recent_org_outcomes(
        &self,
        org_id: &OrgId,
        limit: HistoryLimit,
    ) -> Result<Vec<CommitmentRecord>, StoreError>;
    async fn list_open_commitments(
        &self,
        phone: &PhoneNumber,
    ) -> Result<Vec<CommitmentRecord>, StoreError>;
    async fn list_open_org_commitments(
        &self,
        org_id: &OrgId,
    ) -> Result<Vec<CommitmentRecord>, StoreError>;
    async fn list_due_or_overdue_org_commitments(
        &self,
        org_id: &OrgId,
        through_date: NaiveDate,
    ) -> Result<Vec<CommitmentRecord>, StoreError>;
    async fn list_all_open_commitments(&self) -> Result<Vec<CommitmentRecord>, StoreError>;
    async fn list_all_closed_commitments(&self) -> Result<Vec<CommitmentRecord>, StoreError>;
    async fn record_outcome(
        &self,
        phone: &PhoneNumber,
        id: &CommitmentId,
        outcome: OutcomeStatus,
    ) -> Result<CommitmentRecord, StoreError>;
    async fn record_org_outcome(
        &self,
        org_id: &OrgId,
        id: &CommitmentId,
        outcome: OutcomeStatus,
    ) -> Result<CommitmentRecord, StoreError>;

    /// Appends or updates ordered draft/promise/renegotiation steps in `commitment_revisions`.
    async fn save_commitment_revisions(
        &self,
        revisions: &[CommitmentRevision],
    ) -> Result<(), StoreError>;
    /// Marks any currently `Observable` revisions of `commitment_id` as `SupersededByRenegotiation`.
    async fn supersede_observable_revisions(
        &self,
        commitment_id: &CommitmentId,
    ) -> Result<(), StoreError>;
    async fn list_commitment_revisions(
        &self,
        commitment_id: &CommitmentId,
    ) -> Result<Vec<CommitmentRevision>, StoreError>;
    async fn list_all_revisions(&self) -> Result<Vec<CommitmentRevision>, StoreError>;

    /// Persists a structured Job-1 conversation/suggestion feedback event.
    async fn record_suggestion_feedback(
        &self,
        feedback: SuggestionFeedbackRecord,
    ) -> Result<(), StoreError>;
    async fn list_suggestion_feedback(
        &self,
        org_id: Option<&OrgId>,
    ) -> Result<Vec<SuggestionFeedbackRecord>, StoreError>;

    /// Records an outbound morning brief or reminder check-in if not already sent for
    /// `(recipient_phone, kind, local_date, commitment_id)`. Returns `true` if newly recorded.
    async fn record_check_in_if_new(&self, check_in: OutreachCheckIn) -> Result<bool, StoreError>;
    /// Resolves open `Unanswered` check-ins matching `phone` (and optional `commitment_id`).
    async fn resolve_open_check_ins(
        &self,
        phone: &PhoneNumber,
        commitment_id: Option<&CommitmentId>,
        status: CheckInStatus,
        now: DateTime<Utc>,
    ) -> Result<usize, StoreError>;
    async fn list_check_ins(
        &self,
        org_id: Option<&OrgId>,
    ) -> Result<Vec<OutreachCheckIn>, StoreError>;
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct LedgerSnapshot {
    #[serde(default)]
    organisations: HashMap<String, Organisation>,
    #[serde(default)]
    users: HashMap<String, User>,
    #[serde(default)]
    processed_messages: HashMap<String, String>,
    #[serde(default)]
    sessions: HashMap<String, Session>,
    #[serde(default)]
    commitments: Vec<CommitmentRecord>,
    #[serde(default)]
    revisions: Vec<CommitmentRevision>,
    #[serde(default)]
    suggestion_feedback: Vec<SuggestionFeedbackRecord>,
    #[serde(default)]
    check_ins: Vec<OutreachCheckIn>,
}

/// Zero-dependency atomic JSON file store (also supports pure in-memory mode for tests).
pub struct JsonFileStore {
    path: Option<PathBuf>,
    state: RwLock<LedgerSnapshot>,
}

impl JsonFileStore {
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            path: None,
            state: RwLock::new(LedgerSnapshot::default()),
        }
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref().to_path_buf();
        let snapshot = if path.exists() {
            let bytes = std::fs::read(&path)?;
            serde_json::from_slice(&bytes)?
        } else {
            LedgerSnapshot::default()
        };

        Ok(Self {
            path: Some(path),
            state: RwLock::new(snapshot),
        })
    }

    fn persist_locked(&self, snapshot: &LedgerSnapshot) -> Result<(), StoreError> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(snapshot)?;
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[async_trait]
impl Store for JsonFileStore {
    async fn create_org(&self, org: Organisation) -> Result<(), StoreError> {
        let mut guard = self.state.write().await;
        guard.organisations.insert(org.id.as_str().to_string(), org);
        self.persist_locked(&guard)
    }

    async fn get_org(&self, id: &OrgId) -> Result<Option<Organisation>, StoreError> {
        let guard = self.state.read().await;
        Ok(guard.organisations.get(id.as_str()).cloned())
    }

    async fn upsert_user(&self, user: User) -> Result<(), StoreError> {
        let mut guard = self.state.write().await;
        guard.users.insert(user.phone.as_str().to_string(), user);
        self.persist_locked(&guard)
    }

    async fn get_user_by_phone(&self, phone: &PhoneNumber) -> Result<Option<User>, StoreError> {
        let guard = self.state.read().await;
        Ok(guard.users.get(phone.as_str()).cloned())
    }

    async fn list_org_users(&self, org_id: &OrgId) -> Result<Vec<User>, StoreError> {
        let guard = self.state.read().await;
        Ok(guard
            .users
            .values()
            .filter(|u| u.org_id == *org_id)
            .cloned()
            .collect())
    }

    async fn record_message_if_new(
        &self,
        message_uuid: &ProviderMessageId,
    ) -> Result<bool, StoreError> {
        let mut guard = self.state.write().await;
        if guard.processed_messages.contains_key(message_uuid.as_str()) {
            return Ok(false);
        }
        guard
            .processed_messages
            .insert(message_uuid.as_str().to_string(), Utc::now().to_rfc3339());
        self.persist_locked(&guard)?;
        Ok(true)
    }

    async fn get_session(&self, phone: &PhoneNumber) -> Result<Option<Session>, StoreError> {
        let guard = self.state.read().await;
        Ok(guard.sessions.get(phone.as_str()).cloned())
    }

    async fn save_session(&self, session: Session) -> Result<(), StoreError> {
        let mut guard = self.state.write().await;
        guard
            .sessions
            .insert(session.phone.as_str().to_string(), session);
        self.persist_locked(&guard)
    }

    async fn save_commitment(&self, record: CommitmentRecord) -> Result<(), StoreError> {
        let mut guard = self.state.write().await;
        if let Some(existing) = guard.commitments.iter_mut().find(|c| c.id == record.id) {
            *existing = record;
        } else {
            guard.commitments.push(record);
        }
        self.persist_locked(&guard)
    }

    async fn get_commitment(
        &self,
        id: &CommitmentId,
    ) -> Result<Option<CommitmentRecord>, StoreError> {
        let guard = self.state.read().await;
        Ok(guard.commitments.iter().find(|c| c.id == *id).cloned())
    }

    async fn list_recent_outcomes(
        &self,
        phone: &PhoneNumber,
        limit: HistoryLimit,
    ) -> Result<Vec<CommitmentRecord>, StoreError> {
        let guard = self.state.read().await;
        let mut items: Vec<CommitmentRecord> = guard
            .commitments
            .iter()
            .filter(|c| {
                (c.owner_phone == *phone || c.responsible_phone.as_ref() == Some(phone))
                    && c.outcome.is_closed()
            })
            .cloned()
            .collect();
        items.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        items.truncate(limit.get());
        Ok(items)
    }

    async fn list_recent_org_outcomes(
        &self,
        org_id: &OrgId,
        limit: HistoryLimit,
    ) -> Result<Vec<CommitmentRecord>, StoreError> {
        let guard = self.state.read().await;
        let mut items: Vec<CommitmentRecord> = guard
            .commitments
            .iter()
            .filter(|c| c.org_id.as_ref() == Some(org_id) && c.outcome.is_closed())
            .cloned()
            .collect();
        items.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        items.truncate(limit.get());
        Ok(items)
    }

    async fn list_open_commitments(
        &self,
        phone: &PhoneNumber,
    ) -> Result<Vec<CommitmentRecord>, StoreError> {
        let guard = self.state.read().await;
        let items = guard
            .commitments
            .iter()
            .filter(|c| {
                (c.owner_phone == *phone || c.responsible_phone.as_ref() == Some(phone))
                    && !c.outcome.is_closed()
            })
            .cloned()
            .collect();
        Ok(items)
    }

    async fn list_open_org_commitments(
        &self,
        org_id: &OrgId,
    ) -> Result<Vec<CommitmentRecord>, StoreError> {
        let guard = self.state.read().await;
        let items = guard
            .commitments
            .iter()
            .filter(|c| c.org_id.as_ref() == Some(org_id) && !c.outcome.is_closed())
            .cloned()
            .collect();
        Ok(items)
    }

    async fn list_due_or_overdue_org_commitments(
        &self,
        org_id: &OrgId,
        through_date: NaiveDate,
    ) -> Result<Vec<CommitmentRecord>, StoreError> {
        let guard = self.state.read().await;
        let mut items: Vec<CommitmentRecord> = guard
            .commitments
            .iter()
            .filter(|c| {
                c.org_id.as_ref() == Some(org_id)
                    && !c.outcome.is_closed()
                    && c.effective_due_date.is_some_and(|d| d <= through_date)
            })
            .cloned()
            .collect();
        items.sort_by_key(|c| c.effective_due_date);
        Ok(items)
    }

    async fn list_all_open_commitments(&self) -> Result<Vec<CommitmentRecord>, StoreError> {
        let guard = self.state.read().await;
        Ok(guard
            .commitments
            .iter()
            .filter(|c| !c.outcome.is_closed())
            .cloned()
            .collect())
    }

    async fn list_all_closed_commitments(&self) -> Result<Vec<CommitmentRecord>, StoreError> {
        let guard = self.state.read().await;
        let items = guard
            .commitments
            .iter()
            .filter(|c| c.outcome.is_closed())
            .cloned()
            .collect();
        Ok(items)
    }

    async fn record_outcome(
        &self,
        phone: &PhoneNumber,
        id: &CommitmentId,
        outcome: OutcomeStatus,
    ) -> Result<CommitmentRecord, StoreError> {
        let mut guard = self.state.write().await;
        let updated = {
            let record = guard
                .commitments
                .iter_mut()
                .find(|c| {
                    (c.owner_phone == *phone || c.responsible_phone.as_ref() == Some(phone))
                        && c.id == *id
                })
                .ok_or_else(|| StoreError::NotFound(id.clone()))?;
            record.outcome = outcome;
            record.observed_at = Some(Utc::now());
            record.clone()
        };
        self.persist_locked(&guard)?;
        Ok(updated)
    }

    async fn record_org_outcome(
        &self,
        org_id: &OrgId,
        id: &CommitmentId,
        outcome: OutcomeStatus,
    ) -> Result<CommitmentRecord, StoreError> {
        let mut guard = self.state.write().await;
        let updated = {
            let record = guard
                .commitments
                .iter_mut()
                .find(|c| c.org_id.as_ref() == Some(org_id) && c.id == *id)
                .ok_or_else(|| StoreError::NotFound(id.clone()))?;
            record.outcome = outcome;
            record.observed_at = Some(Utc::now());
            record.clone()
        };
        self.persist_locked(&guard)?;
        Ok(updated)
    }

    async fn save_commitment_revisions(
        &self,
        revisions: &[CommitmentRevision],
    ) -> Result<(), StoreError> {
        let mut guard = self.state.write().await;
        for rev in revisions {
            if let Some(existing) = guard.revisions.iter_mut().find(|r| r.id == rev.id) {
                *existing = rev.clone();
            } else {
                guard.revisions.push(rev.clone());
            }
        }
        self.persist_locked(&guard)
    }

    async fn supersede_observable_revisions(
        &self,
        commitment_id: &CommitmentId,
    ) -> Result<(), StoreError> {
        let mut guard = self.state.write().await;
        for rev in &mut guard.revisions {
            if rev.commitment_id.as_ref() == Some(commitment_id)
                && rev.censoring == OutcomeCensoring::Observable
            {
                rev.censoring = OutcomeCensoring::SupersededByRenegotiation;
            }
        }
        self.persist_locked(&guard)
    }

    async fn list_commitment_revisions(
        &self,
        commitment_id: &CommitmentId,
    ) -> Result<Vec<CommitmentRevision>, StoreError> {
        let guard = self.state.read().await;
        let mut out: Vec<CommitmentRevision> = guard
            .revisions
            .iter()
            .filter(|r| r.commitment_id.as_ref() == Some(commitment_id))
            .cloned()
            .collect();
        out.sort_by_key(|r| r.revision_index);
        Ok(out)
    }

    async fn list_all_revisions(&self) -> Result<Vec<CommitmentRevision>, StoreError> {
        let guard = self.state.read().await;
        let mut out = guard.revisions.clone();
        out.sort_by_key(|r| (r.created_at, r.revision_index));
        Ok(out)
    }

    async fn record_suggestion_feedback(
        &self,
        feedback: SuggestionFeedbackRecord,
    ) -> Result<(), StoreError> {
        let mut guard = self.state.write().await;
        guard.suggestion_feedback.push(feedback);
        self.persist_locked(&guard)
    }

    async fn list_suggestion_feedback(
        &self,
        org_id: Option<&OrgId>,
    ) -> Result<Vec<SuggestionFeedbackRecord>, StoreError> {
        let guard = self.state.read().await;
        Ok(guard
            .suggestion_feedback
            .iter()
            .filter(|f| org_id.is_none_or(|oid| f.org_id.as_ref() == Some(oid)))
            .cloned()
            .collect())
    }

    async fn record_check_in_if_new(&self, check_in: OutreachCheckIn) -> Result<bool, StoreError> {
        let mut guard = self.state.write().await;
        let dup = guard.check_ins.iter().any(|c| {
            c.recipient_phone == check_in.recipient_phone
                && c.kind == check_in.kind
                && c.local_date == check_in.local_date
                && c.commitment_id == check_in.commitment_id
        });
        if dup {
            return Ok(false);
        }
        guard.check_ins.push(check_in);
        self.persist_locked(&guard)?;
        Ok(true)
    }

    async fn resolve_open_check_ins(
        &self,
        phone: &PhoneNumber,
        commitment_id: Option<&CommitmentId>,
        status: CheckInStatus,
        now: DateTime<Utc>,
    ) -> Result<usize, StoreError> {
        let mut guard = self.state.write().await;
        let mut count = 0_usize;
        for c in &mut guard.check_ins {
            if c.recipient_phone == *phone
                && c.status == CheckInStatus::Unanswered
                && commitment_id.is_none_or(|cid| c.commitment_id.as_ref() == Some(cid))
            {
                c.status = status;
                c.responded_at = Some(now);
                count += 1;
            }
        }
        if count > 0 {
            self.persist_locked(&guard)?;
        }
        Ok(count)
    }

    async fn list_check_ins(
        &self,
        org_id: Option<&OrgId>,
    ) -> Result<Vec<OutreachCheckIn>, StoreError> {
        let guard = self.state.read().await;
        Ok(guard
            .check_ins
            .iter()
            .filter(|c| org_id.is_none_or(|oid| c.org_id.as_ref() == Some(oid)))
            .cloned()
            .collect())
    }
}
