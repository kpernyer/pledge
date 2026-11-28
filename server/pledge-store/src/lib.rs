pub mod turso_store;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use chrono::Utc;
use pledge_domain::{
    CommitmentId, CommitmentRecord, HistoryLimit, OutcomeStatus, PhoneNumber, Session,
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

/// Persistence interface for SMS sessions and the commitment ledger.
#[async_trait]
pub trait Store: Send + Sync {
    async fn get_session(&self, phone: &PhoneNumber) -> Result<Option<Session>, StoreError>;
    async fn save_session(&self, session: Session) -> Result<(), StoreError>;

    async fn save_commitment(&self, record: CommitmentRecord) -> Result<(), StoreError>;
    async fn list_recent_outcomes(
        &self,
        phone: &PhoneNumber,
        limit: HistoryLimit,
    ) -> Result<Vec<CommitmentRecord>, StoreError>;
    async fn list_open_commitments(
        &self,
        phone: &PhoneNumber,
    ) -> Result<Vec<CommitmentRecord>, StoreError>;
    async fn list_all_closed_commitments(&self) -> Result<Vec<CommitmentRecord>, StoreError>;
    async fn record_outcome(
        &self,
        phone: &PhoneNumber,
        id: &CommitmentId,
        outcome: OutcomeStatus,
    ) -> Result<CommitmentRecord, StoreError>;
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct LedgerSnapshot {
    sessions: HashMap<String, Session>,
    commitments: Vec<CommitmentRecord>,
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
        guard.commitments.push(record);
        self.persist_locked(&guard)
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
            .filter(|c| c.owner_phone == *phone && c.outcome.is_closed())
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
            .filter(|c| c.owner_phone == *phone && !c.outcome.is_closed())
            .cloned()
            .collect();
        Ok(items)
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
                .find(|c| c.owner_phone == *phone && c.id == *id)
                .ok_or_else(|| StoreError::NotFound(id.clone()))?;
            record.outcome = outcome;
            record.observed_at = Some(Utc::now());
            record.clone()
        };
        self.persist_locked(&guard)?;
        Ok(updated)
    }
}
