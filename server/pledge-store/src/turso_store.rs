use std::path::Path;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use pledge_domain::{
    CheckInStatus, CommitmentId, CommitmentRecord, CommitmentRevision, DraftOffer, HistoryLimit,
    OrgId, Organisation, OutcomeCensoring, OutcomeStatus, OutreachCheckIn, PhoneNumber,
    ProviderMessageId, Session, SessionState, SuggestionFeedbackRecord, TopicLabel, User,
};
use turso::{Builder, Connection, Database};

use crate::{Store, StoreError};

/// Schema generation tag stored in `schema_meta`; bumping resets stale pre-v2 dev databases cleanly.
const SCHEMA_VERSION: &str = "v2_sequence_and_collaboration";

/// Pure-Rust Turso (SQLite-compatible) persistence backend with normalized relational tables for:
/// 1. `organisations` & `users` (personal vs. organisational identity, 2FA verification, compliance)
/// 2. `processed_messages` (Vonage webhook idempotency)
/// 3. `sessions` & `session_threads` (SQL-visible multi-threaded drafts & offers)
/// 4. `commitments` (accepted promises with immutable original text + queryable effective due dates)
/// 5. `commitment_revisions` (sequence-preserving Job-2 history & censored counterfactual drafts)
/// 6. `suggestion_feedback` (structured Job-1 dialog & offer resolution ground truth)
/// 7. `outreach_check_ins` (deduplicated morning briefs & reminders; unanswered kept as `unanswered`)
pub struct TursoStore {
    _db: Database,
    conn: Connection,
}

impl TursoStore {
    /// Opens (or creates) a local embedded Turso database file and initializes the v2 schema.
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
        self.ensure_schema_version().await?;
        self.create_core_identity_tables().await?;
        self.create_session_and_thread_tables().await?;
        self.create_commitment_and_revision_tables().await?;
        self.create_feedback_and_checkin_tables().await?;
        Ok(())
    }

    async fn ensure_schema_version(&self) -> Result<(), StoreError> {
        self.conn
            .execute(
                "CREATE TABLE IF NOT EXISTS schema_meta (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                )",
                (),
            )
            .await?;

        let mut rows = self
            .conn
            .query("SELECT value FROM schema_meta WHERE key = 'version'", ())
            .await?;
        let current = if let Some(row) = rows.next().await? {
            let v: String = row.get(0)?;
            Some(v)
        } else {
            None
        };
        drop(rows);

        if current.as_deref() != Some(SCHEMA_VERSION) {
            for table in [
                "outreach_check_ins",
                "suggestion_feedback",
                "commitment_revisions",
                "commitments",
                "session_threads",
                "sessions",
                "processed_messages",
                "users",
                "organisations",
            ] {
                let sql = format!("DROP TABLE IF EXISTS {table}");
                self.conn.execute(&sql, ()).await?;
            }
            self.conn
                .execute(
                    "INSERT INTO schema_meta (key, value) VALUES ('version', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    [SCHEMA_VERSION],
                )
                .await?;
        }
        Ok(())
    }

    async fn create_core_identity_tables(&self) -> Result<(), StoreError> {
        self.conn
            .execute(
                "CREATE TABLE IF NOT EXISTS organisations (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    org_json TEXT NOT NULL,
                    created_at TEXT NOT NULL
                )",
                (),
            )
            .await?;

        self.conn
            .execute(
                "CREATE TABLE IF NOT EXISTS users (
                    id TEXT PRIMARY KEY,
                    org_id TEXT NOT NULL,
                    phone TEXT NOT NULL UNIQUE,
                    display_name TEXT NOT NULL,
                    is_verified INTEGER NOT NULL DEFAULT 0,
                    opted_out INTEGER NOT NULL DEFAULT 0,
                    user_json TEXT NOT NULL,
                    created_at TEXT NOT NULL
                )",
                (),
            )
            .await?;

        self.conn
            .execute(
                "CREATE INDEX IF NOT EXISTS idx_users_org_verified_active
                 ON users (org_id, is_verified, opted_out)",
                (),
            )
            .await?;

        self.conn
            .execute(
                "CREATE TABLE IF NOT EXISTS processed_messages (
                    message_uuid TEXT PRIMARY KEY,
                    received_at TEXT NOT NULL
                )",
                (),
            )
            .await?;
        Ok(())
    }

    async fn create_session_and_thread_tables(&self) -> Result<(), StoreError> {
        self.conn
            .execute(
                "CREATE TABLE IF NOT EXISTS sessions (
                    phone TEXT PRIMARY KEY,
                    active_thread_id TEXT NOT NULL,
                    parked_count INTEGER NOT NULL DEFAULT 0,
                    session_json TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                )",
                (),
            )
            .await?;

        self.conn
            .execute(
                "CREATE TABLE IF NOT EXISTS session_threads (
                    thread_id TEXT PRIMARY KEY,
                    phone TEXT NOT NULL,
                    topic_label TEXT NOT NULL,
                    is_active INTEGER NOT NULL,
                    stage TEXT NOT NULL,
                    draft_proposal TEXT NOT NULL,
                    offered_kind TEXT,
                    offered_date TEXT,
                    revision_count INTEGER NOT NULL DEFAULT 0,
                    updated_at TEXT NOT NULL
                )",
                (),
            )
            .await?;

        self.conn
            .execute(
                "CREATE INDEX IF NOT EXISTS idx_session_threads_phone
                 ON session_threads (phone, is_active, updated_at DESC)",
                (),
            )
            .await?;
        Ok(())
    }

    async fn create_commitment_and_revision_tables(&self) -> Result<(), StoreError> {
        self.conn
            .execute(
                "CREATE TABLE IF NOT EXISTS commitments (
                    id TEXT PRIMARY KEY,
                    org_id TEXT,
                    thread_id TEXT,
                    owner_phone TEXT NOT NULL,
                    responsible_phone TEXT,
                    responsible_name TEXT,
                    logged_by_name TEXT,
                    counterparty TEXT,
                    proposal TEXT NOT NULL,
                    initial_due_date TEXT,
                    effective_due_date TEXT,
                    has_fixed_deadline INTEGER NOT NULL DEFAULT 0,
                    predicted_likelihood TEXT NOT NULL,
                    model_version TEXT,
                    pre_commit_revisions INTEGER NOT NULL DEFAULT 0,
                    renegotiation_count INTEGER NOT NULL DEFAULT 0,
                    outcome_status TEXT NOT NULL,
                    is_closed INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL,
                    observed_at TEXT,
                    record_json TEXT NOT NULL
                )",
                (),
            )
            .await?;

        for idx_sql in [
            "CREATE INDEX IF NOT EXISTS idx_commitments_owner_closed_created
             ON commitments (owner_phone, is_closed, created_at DESC)",
            "CREATE INDEX IF NOT EXISTS idx_commitments_responsible_closed_created
             ON commitments (responsible_phone, is_closed, created_at DESC)",
            "CREATE INDEX IF NOT EXISTS idx_commitments_org_closed_created
             ON commitments (org_id, is_closed, created_at DESC)",
            "CREATE INDEX IF NOT EXISTS idx_commitments_org_open_due
             ON commitments (org_id, is_closed, effective_due_date ASC)",
        ] {
            self.conn.execute(idx_sql, ()).await?;
        }

        self.conn
            .execute(
                "CREATE TABLE IF NOT EXISTS commitment_revisions (
                    revision_id TEXT PRIMARY KEY,
                    thread_id TEXT NOT NULL,
                    commitment_id TEXT,
                    org_id TEXT,
                    actor_phone TEXT NOT NULL,
                    revision_index INTEGER NOT NULL,
                    stage TEXT NOT NULL,
                    proposal TEXT NOT NULL,
                    due_date TEXT,
                    has_fixed_deadline INTEGER NOT NULL DEFAULT 0,
                    predicted_likelihood TEXT NOT NULL,
                    model_version TEXT NOT NULL,
                    censoring TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    revision_json TEXT NOT NULL
                )",
                (),
            )
            .await?;

        for idx_sql in [
            "CREATE INDEX IF NOT EXISTS idx_revisions_commitment
             ON commitment_revisions (commitment_id, revision_index ASC)",
            "CREATE INDEX IF NOT EXISTS idx_revisions_thread
             ON commitment_revisions (thread_id, revision_index ASC)",
        ] {
            self.conn.execute(idx_sql, ()).await?;
        }
        Ok(())
    }

    async fn create_feedback_and_checkin_tables(&self) -> Result<(), StoreError> {
        self.conn
            .execute(
                "CREATE TABLE IF NOT EXISTS suggestion_feedback (
                    feedback_id TEXT PRIMARY KEY,
                    org_id TEXT,
                    user_id TEXT,
                    phone TEXT NOT NULL,
                    thread_id TEXT NOT NULL,
                    commitment_id TEXT,
                    suggestion_kind TEXT NOT NULL,
                    offered_date TEXT,
                    resolution_kind TEXT NOT NULL,
                    resolved_date TEXT,
                    recorded_at TEXT NOT NULL,
                    feedback_json TEXT NOT NULL
                )",
                (),
            )
            .await?;

        self.conn
            .execute(
                "CREATE INDEX IF NOT EXISTS idx_suggestion_feedback_org_time
                 ON suggestion_feedback (org_id, recorded_at DESC)",
                (),
            )
            .await?;

        self.conn
            .execute(
                "CREATE TABLE IF NOT EXISTS outreach_check_ins (
                    check_in_id TEXT PRIMARY KEY,
                    org_id TEXT,
                    user_id TEXT,
                    recipient_phone TEXT NOT NULL,
                    commitment_id TEXT,
                    commitment_key TEXT NOT NULL,
                    kind TEXT NOT NULL,
                    local_date TEXT NOT NULL,
                    status TEXT NOT NULL,
                    sent_at TEXT NOT NULL,
                    responded_at TEXT,
                    check_in_json TEXT NOT NULL,
                    UNIQUE(recipient_phone, kind, local_date, commitment_key)
                )",
                (),
            )
            .await?;

        self.conn
            .execute(
                "CREATE INDEX IF NOT EXISTS idx_check_ins_open_phone
                 ON outreach_check_ins (recipient_phone, status, sent_at DESC)",
                (),
            )
            .await?;
        Ok(())
    }

    async fn sync_session_threads(&self, session: &Session) -> Result<(), StoreError> {
        self.conn
            .execute(
                "DELETE FROM session_threads WHERE phone = ?1",
                [session.phone.as_str()],
            )
            .await?;

        let updated_at = session.updated_at.to_rfc3339();
        if let Some(info) = describe_thread_state(&session.state) {
            self.conn
                .execute(
                    "INSERT INTO session_threads (
                        thread_id, phone, topic_label, is_active, stage, draft_proposal,
                        offered_kind, offered_date, revision_count, updated_at
                     ) VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?7, ?8, ?9)",
                    (
                        session.active_thread_id.as_str(),
                        session.phone.as_str(),
                        info.label.as_str(),
                        info.stage,
                        info.draft,
                        info.offer_kind,
                        info.offer_date,
                        i64::try_from(session.active_revisions.len()).unwrap_or(0),
                        updated_at,
                    ),
                )
                .await?;
        }

        for parked in &session.parked_topics {
            if let Some(info) = describe_thread_state(&parked.state) {
                self.conn
                    .execute(
                        "INSERT INTO session_threads (
                            thread_id, phone, topic_label, is_active, stage, draft_proposal,
                            offered_kind, offered_date, revision_count, updated_at
                         ) VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, ?7, ?8, ?9)",
                        (
                            parked.thread_id.as_str(),
                            session.phone.as_str(),
                            parked.label.as_str(),
                            info.stage,
                            info.draft,
                            info.offer_kind,
                            info.offer_date,
                            i64::try_from(parked.revisions.len()).unwrap_or(0),
                            parked.updated_at.to_rfc3339(),
                        ),
                    )
                    .await?;
            }
        }
        Ok(())
    }

    async fn query_commitments_json(
        &self,
        mut rows: turso::Rows,
    ) -> Result<Vec<CommitmentRecord>, StoreError> {
        let mut items = Vec::new();
        while let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            items.push(serde_json::from_str(&json)?);
        }
        Ok(items)
    }
}

struct ThreadStateSummary<'a> {
    label: TopicLabel,
    stage: &'static str,
    draft: &'a str,
    offer_kind: Option<&'static str>,
    offer_date: Option<String>,
}

fn describe_thread_state(state: &SessionState) -> Option<ThreadStateSummary<'_>> {
    match state {
        SessionState::Idle => None,
        SessionState::Clarifying { draft, offer, .. } => {
            let (offer_kind, offer_date) = match offer {
                Some(DraftOffer::SelfAndDate(d)) => (Some("self_and_date"), Some(d.to_string())),
                Some(DraftOffer::Date(d)) => (Some("date"), Some(d.to_string())),
                Some(DraftOffer::SelfOwner) => (Some("self_owner"), None),
                None => (None, None),
            };
            Some(ThreadStateSummary {
                label: TopicLabel::from_proposal(draft),
                stage: "clarifying",
                draft: draft.as_str(),
                offer_kind,
                offer_date,
            })
        }
        SessionState::AwaitingConfirmation { proposal, .. } => Some(ThreadStateSummary {
            label: TopicLabel::from_proposal(proposal),
            stage: "awaiting_confirmation",
            draft: proposal.as_str(),
            offer_kind: None,
            offer_date: None,
        }),
    }
}

fn outcome_status_tag(outcome: &OutcomeStatus) -> &'static str {
    match outcome {
        OutcomeStatus::Open => "open",
        OutcomeStatus::DeliveredOnTime => "delivered_on_time",
        OutcomeStatus::DeliveredLate { .. } => "delivered_late",
        OutcomeStatus::DeliveredWithRework { .. } => "delivered_with_rework",
        OutcomeStatus::Missed { .. } => "missed",
        OutcomeStatus::Cancelled => "cancelled",
    }
}

fn opt_text(value: Option<String>) -> turso::Value {
    match value {
        Some(s) => turso::Value::Text(s),
        None => turso::Value::Null,
    }
}

#[async_trait]
impl Store for TursoStore {
    async fn create_org(&self, org: Organisation) -> Result<(), StoreError> {
        let json = serde_json::to_string(&org)?;
        let created_at = org.created_at.to_rfc3339();
        self.conn
            .execute(
                "INSERT INTO organisations (id, name, org_json, created_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET
                     name = excluded.name,
                     org_json = excluded.org_json",
                (org.id.as_str(), org.name.as_str(), json, created_at),
            )
            .await?;
        Ok(())
    }

    async fn get_org(&self, id: &OrgId) -> Result<Option<Organisation>, StoreError> {
        let mut rows = self
            .conn
            .query(
                "SELECT org_json FROM organisations WHERE id = ?1",
                [id.as_str()],
            )
            .await?;
        if let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            Ok(Some(serde_json::from_str(&json)?))
        } else {
            Ok(None)
        }
    }

    async fn upsert_user(&self, user: User) -> Result<(), StoreError> {
        let json = serde_json::to_string(&user)?;
        let created_at = user.created_at.to_rfc3339();
        let is_verified = i64::from(user.verified_at.is_some());
        let opted_out = i64::from(user.opted_out);
        self.conn
            .execute(
                "INSERT INTO users (
                    id, org_id, phone, display_name, is_verified, opted_out, user_json, created_at
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(phone) DO UPDATE SET
                     org_id = excluded.org_id,
                     display_name = excluded.display_name,
                     is_verified = excluded.is_verified,
                     opted_out = excluded.opted_out,
                     user_json = excluded.user_json",
                (
                    user.id.as_str(),
                    user.org_id.as_str(),
                    user.phone.as_str(),
                    user.display_name.as_str(),
                    is_verified,
                    opted_out,
                    json,
                    created_at,
                ),
            )
            .await?;
        Ok(())
    }

    async fn get_user_by_phone(&self, phone: &PhoneNumber) -> Result<Option<User>, StoreError> {
        let mut rows = self
            .conn
            .query(
                "SELECT user_json FROM users WHERE phone = ?1",
                [phone.as_str()],
            )
            .await?;
        if let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            Ok(Some(serde_json::from_str(&json)?))
        } else {
            Ok(None)
        }
    }

    async fn list_org_users(&self, org_id: &OrgId) -> Result<Vec<User>, StoreError> {
        let mut rows = self
            .conn
            .query(
                "SELECT user_json FROM users WHERE org_id = ?1 ORDER BY created_at ASC",
                [org_id.as_str()],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            out.push(serde_json::from_str(&json)?);
        }
        Ok(out)
    }

    async fn record_message_if_new(
        &self,
        message_uuid: &ProviderMessageId,
    ) -> Result<bool, StoreError> {
        let mut existing = self
            .conn
            .query(
                "SELECT 1 FROM processed_messages WHERE message_uuid = ?1",
                [message_uuid.as_str()],
            )
            .await?;
        if existing.next().await?.is_some() {
            return Ok(false);
        }
        let now = Utc::now().to_rfc3339();
        self.conn
            .execute(
                "INSERT OR IGNORE INTO processed_messages (message_uuid, received_at) VALUES (?1, ?2)",
                (message_uuid.as_str(), now),
            )
            .await?;
        Ok(true)
    }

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
            Ok(Some(serde_json::from_str(&json)?))
        } else {
            Ok(None)
        }
    }

    async fn save_session(&self, session: Session) -> Result<(), StoreError> {
        let json = serde_json::to_string(&session)?;
        let updated_at = session.updated_at.to_rfc3339();
        let parked_count = i64::try_from(session.parked_topics.len()).unwrap_or(0);
        self.conn
            .execute(
                "INSERT INTO sessions (phone, active_thread_id, parked_count, session_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(phone) DO UPDATE SET
                     active_thread_id = excluded.active_thread_id,
                     parked_count = excluded.parked_count,
                     session_json = excluded.session_json,
                     updated_at = excluded.updated_at",
                (
                    session.phone.as_str(),
                    session.active_thread_id.as_str(),
                    parked_count,
                    json,
                    updated_at,
                ),
            )
            .await?;
        self.sync_session_threads(&session).await
    }

    async fn save_commitment(&self, record: CommitmentRecord) -> Result<(), StoreError> {
        let json = serde_json::to_string(&record)?;
        let created_at = record.created_at.to_rfc3339();
        let observed_at = record.observed_at.map(|dt| dt.to_rfc3339());
        let is_closed = i64::from(record.outcome.is_closed());
        let likelihood = record.predicted_likelihood.to_string();
        let org_id = record.org_id.as_ref().map(|o| o.as_str().to_string());
        let thread_id = record.thread_id.as_ref().map(|t| t.as_str().to_string());
        let resp_phone = record
            .responsible_phone
            .as_ref()
            .map(|p| p.as_str().to_string());
        let resp_name = record.responsible.as_ref().map(|n| n.as_str().to_string());
        let logged_by = record.logged_by.as_ref().map(|n| n.as_str().to_string());
        let counterparty = record.counterparty.as_ref().map(|c| c.as_str().to_string());
        let initial_due = record.initial_due_date.map(|d| d.to_string());
        let effective_due = record.effective_due_date.map(|d| d.to_string());
        let has_fixed = i64::from(record.has_fixed_deadline);
        let model_ver = record
            .model_version
            .as_ref()
            .map(|m| m.as_str().to_string());
        let pre_rev = i64::from(record.pre_commit_revisions);
        let reneg_cnt = i64::from(record.renegotiation_count);
        let out_tag = outcome_status_tag(&record.outcome);

        let params = vec![
            turso::Value::Text(record.id.as_str().to_string()),
            opt_text(org_id),
            opt_text(thread_id),
            turso::Value::Text(record.owner_phone.as_str().to_string()),
            opt_text(resp_phone),
            opt_text(resp_name),
            opt_text(logged_by),
            opt_text(counterparty),
            turso::Value::Text(record.proposal.as_str().to_string()),
            opt_text(initial_due),
            opt_text(effective_due),
            turso::Value::Integer(has_fixed),
            turso::Value::Text(likelihood),
            opt_text(model_ver),
            turso::Value::Integer(pre_rev),
            turso::Value::Integer(reneg_cnt),
            turso::Value::Text(out_tag.to_string()),
            turso::Value::Integer(is_closed),
            turso::Value::Text(created_at),
            opt_text(observed_at),
            turso::Value::Text(json),
        ];

        self.conn
            .execute(
                "INSERT INTO commitments (
                    id, org_id, thread_id, owner_phone, responsible_phone, responsible_name,
                    logged_by_name, counterparty, proposal, initial_due_date, effective_due_date,
                    has_fixed_deadline, predicted_likelihood, model_version, pre_commit_revisions,
                    renegotiation_count, outcome_status, is_closed, created_at, observed_at, record_json
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)
                 ON CONFLICT(id) DO UPDATE SET
                     org_id = excluded.org_id,
                     responsible_phone = excluded.responsible_phone,
                     responsible_name = excluded.responsible_name,
                     effective_due_date = excluded.effective_due_date,
                     renegotiation_count = excluded.renegotiation_count,
                     outcome_status = excluded.outcome_status,
                     is_closed = excluded.is_closed,
                     observed_at = excluded.observed_at,
                     record_json = excluded.record_json",
                params,
            )
            .await?;
        Ok(())
    }

    async fn get_commitment(
        &self,
        id: &CommitmentId,
    ) -> Result<Option<CommitmentRecord>, StoreError> {
        let mut rows = self
            .conn
            .query(
                "SELECT record_json FROM commitments WHERE id = ?1",
                [id.as_str()],
            )
            .await?;
        if let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            Ok(Some(serde_json::from_str(&json)?))
        } else {
            Ok(None)
        }
    }

    async fn list_recent_outcomes(
        &self,
        phone: &PhoneNumber,
        limit: HistoryLimit,
    ) -> Result<Vec<CommitmentRecord>, StoreError> {
        let limit_i64 = i64::try_from(limit.get()).unwrap_or(5);
        let rows = self
            .conn
            .query(
                "SELECT record_json FROM commitments
                 WHERE (owner_phone = ?1 OR responsible_phone = ?1) AND is_closed = 1
                 ORDER BY created_at DESC
                 LIMIT ?2",
                (phone.as_str(), limit_i64),
            )
            .await?;
        self.query_commitments_json(rows).await
    }

    async fn list_recent_org_outcomes(
        &self,
        org_id: &OrgId,
        limit: HistoryLimit,
    ) -> Result<Vec<CommitmentRecord>, StoreError> {
        let limit_i64 = i64::try_from(limit.get()).unwrap_or(5);
        let rows = self
            .conn
            .query(
                "SELECT record_json FROM commitments
                 WHERE org_id = ?1 AND is_closed = 1
                 ORDER BY created_at DESC
                 LIMIT ?2",
                (org_id.as_str(), limit_i64),
            )
            .await?;
        self.query_commitments_json(rows).await
    }

    async fn list_open_commitments(
        &self,
        phone: &PhoneNumber,
    ) -> Result<Vec<CommitmentRecord>, StoreError> {
        let rows = self
            .conn
            .query(
                "SELECT record_json FROM commitments
                 WHERE (owner_phone = ?1 OR responsible_phone = ?1) AND is_closed = 0
                 ORDER BY COALESCE(effective_due_date, '9999-12-31') ASC, created_at DESC",
                [phone.as_str()],
            )
            .await?;
        self.query_commitments_json(rows).await
    }

    async fn list_open_org_commitments(
        &self,
        org_id: &OrgId,
    ) -> Result<Vec<CommitmentRecord>, StoreError> {
        let rows = self
            .conn
            .query(
                "SELECT record_json FROM commitments
                 WHERE org_id = ?1 AND is_closed = 0
                 ORDER BY COALESCE(effective_due_date, '9999-12-31') ASC, created_at DESC",
                [org_id.as_str()],
            )
            .await?;
        self.query_commitments_json(rows).await
    }

    async fn list_due_or_overdue_org_commitments(
        &self,
        org_id: &OrgId,
        through_date: NaiveDate,
    ) -> Result<Vec<CommitmentRecord>, StoreError> {
        let through_str = through_date.to_string();
        let rows = self
            .conn
            .query(
                "SELECT record_json FROM commitments
                 WHERE org_id = ?1 AND is_closed = 0
                   AND effective_due_date IS NOT NULL
                   AND effective_due_date <= ?2
                 ORDER BY effective_due_date ASC, created_at ASC",
                (org_id.as_str(), through_str),
            )
            .await?;
        self.query_commitments_json(rows).await
    }

    async fn list_all_open_commitments(&self) -> Result<Vec<CommitmentRecord>, StoreError> {
        let rows = self
            .conn
            .query(
                "SELECT record_json FROM commitments WHERE is_closed = 0 ORDER BY created_at DESC",
                (),
            )
            .await?;
        self.query_commitments_json(rows).await
    }

    async fn list_all_closed_commitments(&self) -> Result<Vec<CommitmentRecord>, StoreError> {
        let rows = self
            .conn
            .query(
                "SELECT record_json FROM commitments WHERE is_closed = 1 ORDER BY created_at DESC",
                (),
            )
            .await?;
        self.query_commitments_json(rows).await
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
                 WHERE (owner_phone = ?1 OR responsible_phone = ?1) AND id = ?2",
                (phone.as_str(), id.as_str()),
            )
            .await?;

        let Some(row) = rows.next().await? else {
            return Err(StoreError::NotFound(id.clone()));
        };
        let json: String = row.get(0)?;
        drop(rows);

        let mut record: CommitmentRecord = serde_json::from_str(&json)?;
        record.outcome = outcome;
        record.observed_at = Some(Utc::now());
        self.save_commitment(record.clone()).await?;
        Ok(record)
    }

    async fn record_org_outcome(
        &self,
        org_id: &OrgId,
        id: &CommitmentId,
        outcome: OutcomeStatus,
    ) -> Result<CommitmentRecord, StoreError> {
        let mut rows = self
            .conn
            .query(
                "SELECT record_json FROM commitments WHERE org_id = ?1 AND id = ?2",
                (org_id.as_str(), id.as_str()),
            )
            .await?;

        let Some(row) = rows.next().await? else {
            return Err(StoreError::NotFound(id.clone()));
        };
        let json: String = row.get(0)?;
        drop(rows);

        let mut record: CommitmentRecord = serde_json::from_str(&json)?;
        record.outcome = outcome;
        record.observed_at = Some(Utc::now());
        self.save_commitment(record.clone()).await?;
        Ok(record)
    }

    async fn save_commitment_revisions(
        &self,
        revisions: &[CommitmentRevision],
    ) -> Result<(), StoreError> {
        for rev in revisions {
            let json = serde_json::to_string(rev)?;
            let cid = rev.commitment_id.as_ref().map(|c| c.as_str().to_string());
            let oid = rev.org_id.as_ref().map(|o| o.as_str().to_string());
            let due = rev.due_date.map(|d| d.to_string());
            let fixed = i64::from(rev.has_fixed_deadline);
            let likelihood = rev.forecast.success_likelihood().to_string();
            let rev_idx = i64::from(rev.revision_index.get());
            let created = rev.created_at.to_rfc3339();

            let params = vec![
                turso::Value::Text(rev.id.as_str().to_string()),
                turso::Value::Text(rev.thread_id.as_str().to_string()),
                opt_text(cid),
                opt_text(oid),
                turso::Value::Text(rev.actor_phone.as_str().to_string()),
                turso::Value::Integer(rev_idx),
                turso::Value::Text(rev.stage.as_str().to_string()),
                turso::Value::Text(rev.proposal.as_str().to_string()),
                opt_text(due),
                turso::Value::Integer(fixed),
                turso::Value::Text(likelihood),
                turso::Value::Text(rev.model_version.as_str().to_string()),
                turso::Value::Text(rev.censoring.as_str().to_string()),
                turso::Value::Text(created),
                turso::Value::Text(json),
            ];

            self.conn
                .execute(
                    "INSERT INTO commitment_revisions (
                        revision_id, thread_id, commitment_id, org_id, actor_phone, revision_index,
                        stage, proposal, due_date, has_fixed_deadline, predicted_likelihood,
                        model_version, censoring, created_at, revision_json
                     )
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                     ON CONFLICT(revision_id) DO UPDATE SET
                         commitment_id = excluded.commitment_id,
                         censoring = excluded.censoring,
                         revision_json = excluded.revision_json",
                    params,
                )
                .await?;
        }
        Ok(())
    }

    async fn supersede_observable_revisions(
        &self,
        commitment_id: &CommitmentId,
    ) -> Result<(), StoreError> {
        let mut rows = self
            .conn
            .query(
                "SELECT revision_json FROM commitment_revisions
                 WHERE commitment_id = ?1 AND censoring = 'observable'",
                [commitment_id.as_str()],
            )
            .await?;
        let mut updated = Vec::new();
        while let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            let mut rev: CommitmentRevision = serde_json::from_str(&json)?;
            rev.censoring = OutcomeCensoring::SupersededByRenegotiation;
            updated.push(rev);
        }
        drop(rows);
        self.save_commitment_revisions(&updated).await
    }

    async fn list_commitment_revisions(
        &self,
        commitment_id: &CommitmentId,
    ) -> Result<Vec<CommitmentRevision>, StoreError> {
        let mut rows = self
            .conn
            .query(
                "SELECT revision_json FROM commitment_revisions
                 WHERE commitment_id = ?1
                 ORDER BY revision_index ASC",
                [commitment_id.as_str()],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            out.push(serde_json::from_str(&json)?);
        }
        Ok(out)
    }

    async fn list_all_revisions(&self) -> Result<Vec<CommitmentRevision>, StoreError> {
        let mut rows = self
            .conn
            .query(
                "SELECT revision_json FROM commitment_revisions
                 ORDER BY created_at ASC, revision_index ASC",
                (),
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            out.push(serde_json::from_str(&json)?);
        }
        Ok(out)
    }

    async fn record_suggestion_feedback(
        &self,
        feedback: SuggestionFeedbackRecord,
    ) -> Result<(), StoreError> {
        let json = serde_json::to_string(&feedback)?;
        let oid = feedback.org_id.as_ref().map(|o| o.as_str().to_string());
        let uid = feedback.user_id.as_ref().map(|u| u.as_str().to_string());
        let cid = feedback
            .commitment_id
            .as_ref()
            .map(|c| c.as_str().to_string());
        let offered_date = feedback.subject.offered_date().map(|d| d.to_string());
        let resolved_date = feedback.resolution.resolved_date().map(|d| d.to_string());
        let recorded_at = feedback.recorded_at.to_rfc3339();

        self.conn
            .execute(
                "INSERT INTO suggestion_feedback (
                    feedback_id, org_id, user_id, phone, thread_id, commitment_id,
                    suggestion_kind, offered_date, resolution_kind, resolved_date,
                    recorded_at, feedback_json
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                (
                    feedback.id.as_str(),
                    oid,
                    uid,
                    feedback.phone.as_str(),
                    feedback.thread_id.as_str(),
                    cid,
                    feedback.subject.kind_str(),
                    offered_date,
                    feedback.resolution.kind_str(),
                    resolved_date,
                    recorded_at,
                    json,
                ),
            )
            .await?;
        Ok(())
    }

    async fn list_suggestion_feedback(
        &self,
        org_id: Option<&OrgId>,
    ) -> Result<Vec<SuggestionFeedbackRecord>, StoreError> {
        let mut rows = if let Some(oid) = org_id {
            self.conn
                .query(
                    "SELECT feedback_json FROM suggestion_feedback
                     WHERE org_id = ?1
                     ORDER BY recorded_at ASC",
                    [oid.as_str()],
                )
                .await?
        } else {
            self.conn
                .query(
                    "SELECT feedback_json FROM suggestion_feedback ORDER BY recorded_at ASC",
                    (),
                )
                .await?
        };
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            out.push(serde_json::from_str(&json)?);
        }
        Ok(out)
    }

    async fn record_check_in_if_new(&self, check_in: OutreachCheckIn) -> Result<bool, StoreError> {
        let commitment_key = check_in
            .commitment_id
            .as_ref()
            .map_or_else(String::new, |c| c.as_str().to_string());
        let local_date = check_in.local_date.to_string();

        let mut existing = self
            .conn
            .query(
                "SELECT 1 FROM outreach_check_ins
                 WHERE recipient_phone = ?1 AND kind = ?2 AND local_date = ?3 AND commitment_key = ?4",
                (
                    check_in.recipient_phone.as_str(),
                    check_in.kind.as_str(),
                    local_date.as_str(),
                    commitment_key.as_str(),
                ),
            )
            .await?;
        if existing.next().await?.is_some() {
            return Ok(false);
        }
        drop(existing);

        let json = serde_json::to_string(&check_in)?;
        let oid = check_in.org_id.as_ref().map(|o| o.as_str().to_string());
        let uid = check_in.user_id.as_ref().map(|u| u.as_str().to_string());
        let cid = check_in
            .commitment_id
            .as_ref()
            .map(|c| c.as_str().to_string());
        let sent_at = check_in.sent_at.to_rfc3339();
        let resp_at = check_in.responded_at.map(|t| t.to_rfc3339());

        self.conn
            .execute(
                "INSERT INTO outreach_check_ins (
                    check_in_id, org_id, user_id, recipient_phone, commitment_id, commitment_key,
                    kind, local_date, status, sent_at, responded_at, check_in_json
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                (
                    check_in.id.as_str(),
                    oid,
                    uid,
                    check_in.recipient_phone.as_str(),
                    cid,
                    commitment_key,
                    check_in.kind.as_str(),
                    local_date,
                    check_in.status.as_str(),
                    sent_at,
                    resp_at,
                    json,
                ),
            )
            .await?;
        Ok(true)
    }

    async fn resolve_open_check_ins(
        &self,
        phone: &PhoneNumber,
        commitment_id: Option<&CommitmentId>,
        status: CheckInStatus,
        now: DateTime<Utc>,
    ) -> Result<usize, StoreError> {
        let mut rows = self
            .conn
            .query(
                "SELECT check_in_json FROM outreach_check_ins
                 WHERE recipient_phone = ?1 AND status = 'unanswered'",
                [phone.as_str()],
            )
            .await?;
        let mut matched: Vec<OutreachCheckIn> = Vec::new();
        while let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            let mut item: OutreachCheckIn = serde_json::from_str(&json)?;
            if commitment_id.is_none_or(|cid| item.commitment_id.as_ref() == Some(cid)) {
                item.status = status;
                item.responded_at = Some(now);
                matched.push(item);
            }
        }
        drop(rows);

        let now_str = now.to_rfc3339();
        for item in &matched {
            let json = serde_json::to_string(item)?;
            self.conn
                .execute(
                    "UPDATE outreach_check_ins
                     SET status = ?1, responded_at = ?2, check_in_json = ?3
                     WHERE check_in_id = ?4",
                    (
                        item.status.as_str(),
                        now_str.as_str(),
                        json,
                        item.id.as_str(),
                    ),
                )
                .await?;
        }
        Ok(matched.len())
    }

    async fn list_check_ins(
        &self,
        org_id: Option<&OrgId>,
    ) -> Result<Vec<OutreachCheckIn>, StoreError> {
        let mut rows = if let Some(oid) = org_id {
            self.conn
                .query(
                    "SELECT check_in_json FROM outreach_check_ins
                     WHERE org_id = ?1
                     ORDER BY sent_at ASC",
                    [oid.as_str()],
                )
                .await?
        } else {
            self.conn
                .query(
                    "SELECT check_in_json FROM outreach_check_ins ORDER BY sent_at ASC",
                    (),
                )
                .await?
        };
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            let json: String = row.get(0)?;
            out.push(serde_json::from_str(&json)?);
        }
        Ok(out)
    }
}
