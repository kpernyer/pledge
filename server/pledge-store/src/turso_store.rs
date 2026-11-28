use std::path::Path;

use async_trait::async_trait;
use chrono::Utc;
use pledge_domain::{
    CommitmentId, CommitmentRecord, HistoryLimit, OutcomeStatus, PhoneNumber, Session,
};
use turso::{Builder, Connection, Database};

use crate::{Store, StoreError};

/// Pure-Rust Turso (SQLite-compatible) persistence backend for SMS sessions and commitment memory.
pub struct TursoStore {
    _db: Database,
    conn: Connection,
}

impl TursoStore {
    /// Opens (or creates) a local embedded Turso database file and initializes its schema.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let path_str = path.to_string_lossy().into_owned();
        let db = Builder::new_local(&path_str).build().await?;
        let conn = db.connect()?;
        let store = Self { _db: db, conn };
        store.init_schema().await?;
        Ok(store)
    }

    /// Opens an in-memory pure-Rust Turso database (ideal for fast isolated tests).
    pub async fn in_memory() -> Result<Self, StoreError> {
        let db = Builder::new_local(":memory:").build().await?;
        let conn = db.connect()?;
        let store = Self { _db: db, conn };
        store.init_schema().await?;
        Ok(store)
    }

    async fn init_schema(&self) -> Result<(), StoreError> {
        self.conn
            .execute(
                "CREATE TABLE IF NOT EXISTS sessions (
                    phone TEXT PRIMARY KEY,
                    session_json TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                )",
                (),
            )
            .await?;

        self.conn
            .execute(
                "CREATE TABLE IF NOT EXISTS commitments (
                    id TEXT PRIMARY KEY,
                    owner_phone TEXT NOT NULL,
                    proposal TEXT NOT NULL,
                    predicted_likelihood TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    observed_at TEXT,
                    is_closed INTEGER NOT NULL DEFAULT 0,
                    record_json TEXT NOT NULL
                )",
                (),
            )
            .await?;

        self.conn
            .execute(
                "CREATE INDEX IF NOT EXISTS idx_commitments_owner_closed_created
                 ON commitments (owner_phone, is_closed, created_at DESC)",
                (),
            )
            .await?;

        Ok(())
    }
}

#[async_trait]
impl Store for TursoStore {
    async fn get_session(&self, phone: &PhoneNumber) -> Result<Option<Session>, StoreError> {
        let mut rows = self
            .conn
            .query(
                "SELECT session_json FROM sessions WHERE phone = ?1",
                [phone.as_str()],
            )
            .await?;
        if let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            let session: Session = serde_json::from_str(&json)?;
            Ok(Some(session))
        } else {
            Ok(None)
        }
    }

    async fn save_session(&self, session: Session) -> Result<(), StoreError> {
        let json = serde_json::to_string(&session)?;
        let updated_at = session.updated_at.to_rfc3339();
        self.conn
            .execute(
                "INSERT INTO sessions (phone, session_json, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(phone) DO UPDATE SET
                     session_json = excluded.session_json,
                     updated_at = excluded.updated_at",
                (session.phone.as_str(), json, updated_at),
            )
            .await?;
        Ok(())
    }

    async fn save_commitment(&self, record: CommitmentRecord) -> Result<(), StoreError> {
        let json = serde_json::to_string(&record)?;
        let created_at = record.created_at.to_rfc3339();
        let observed_at = record.observed_at.map(|dt| dt.to_rfc3339());
        let is_closed = i64::from(record.outcome.is_closed());
        let likelihood = record.predicted_likelihood.to_string();

        self.conn
            .execute(
                "INSERT INTO commitments (
                    id, owner_phone, proposal, predicted_likelihood,
                    created_at, observed_at, is_closed, record_json
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                     observed_at = excluded.observed_at,
                     is_closed = excluded.is_closed,
                     record_json = excluded.record_json",
                (
                    record.id.as_str(),
                    record.owner_phone.as_str(),
                    record.proposal.as_str(),
                    likelihood,
                    created_at,
                    observed_at,
                    is_closed,
                    json,
                ),
            )
            .await?;
        Ok(())
    }

    async fn list_recent_outcomes(
        &self,
        phone: &PhoneNumber,
        limit: HistoryLimit,
    ) -> Result<Vec<CommitmentRecord>, StoreError> {
        let limit_i64 = i64::try_from(limit.get()).unwrap_or(5);
        let mut rows = self
            .conn
            .query(
                "SELECT record_json FROM commitments
                 WHERE owner_phone = ?1 AND is_closed = 1
                 ORDER BY created_at DESC
                 LIMIT ?2",
                (phone.as_str(), limit_i64),
            )
            .await?;

        let mut items = Vec::new();
        while let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            items.push(serde_json::from_str(&json)?);
        }
        Ok(items)
    }

    async fn list_open_commitments(
        &self,
        phone: &PhoneNumber,
    ) -> Result<Vec<CommitmentRecord>, StoreError> {
        let mut rows = self
            .conn
            .query(
                "SELECT record_json FROM commitments
                 WHERE owner_phone = ?1 AND is_closed = 0
                 ORDER BY created_at DESC",
                [phone.as_str()],
            )
            .await?;

        let mut items = Vec::new();
        while let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            items.push(serde_json::from_str(&json)?);
        }
        Ok(items)
    }

    async fn list_all_closed_commitments(&self) -> Result<Vec<CommitmentRecord>, StoreError> {
        let mut rows = self
            .conn
            .query(
                "SELECT record_json FROM commitments
                 WHERE is_closed = 1
                 ORDER BY created_at DESC",
                (),
            )
            .await?;

        let mut items = Vec::new();
        while let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            items.push(serde_json::from_str(&json)?);
        }
        Ok(items)
    }

    async fn record_outcome(
        &self,
        phone: &PhoneNumber,
        id: &CommitmentId,
        outcome: OutcomeStatus,
    ) -> Result<CommitmentRecord, StoreError> {
        let mut rows = self
            .conn
            .query(
                "SELECT record_json FROM commitments
                 WHERE owner_phone = ?1 AND id = ?2",
                (phone.as_str(), id.as_str()),
            )
            .await?;

        let Some(row) = rows.next().await? else {
            return Err(StoreError::NotFound(id.clone()));
        };
        let json: String = row.get(0)?;
        let mut record: CommitmentRecord = serde_json::from_str(&json)?;
        record.outcome = outcome;
        record.observed_at = Some(Utc::now());

        let updated_json = serde_json::to_string(&record)?;
        let observed_at = record.observed_at.map(|dt| dt.to_rfc3339());
        let is_closed = i64::from(record.outcome.is_closed());

        self.conn
            .execute(
                "UPDATE commitments
                 SET observed_at = ?1, is_closed = ?2, record_json = ?3
                 WHERE owner_phone = ?4 AND id = ?5",
                (
                    observed_at,
                    is_closed,
                    updated_json,
                    phone.as_str(),
                    id.as_str(),
                ),
            )
            .await?;

        Ok(record)
    }
}
