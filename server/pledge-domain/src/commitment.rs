use std::fmt;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::{
    CounterpartyName, DisplayName, Likelihood, OrgId, OutcomeNote, OwnerName, ProposalText,
};

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CommitmentError {
    #[error("invalid phone number (expected 7..=15 E.164 digits): {0}")]
    InvalidPhoneNumber(String),
    #[error(
        "invalid SMS sender (expected E.164 phone number or 1..=11 char alphanumeric sender ID): {0}"
    )]
    InvalidSmsSender(String),
    #[error("invalid commitment ID (must contain at least 1 alphanumeric character): {0}")]
    InvalidCommitmentId(String),
    #[error("invalid commitment window: due_at ({due_at}) precedes promised_at ({promised_at})")]
    InvertedWindow {
        promised_at: DateTime<Utc>,
        due_at: DateTime<Utc>,
    },
}

/// Normalized E.164 phone number (7..=15 ASCII digits, stored without leading '+' for Vonage).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PhoneNumber(String);

impl PhoneNumber {
    /// Parses and normalizes a phone number into E.164 digits (without leading '+').
    pub fn parse(raw: &str) -> Result<Self, CommitmentError> {
        let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
        if !(7..=15).contains(&digits.len()) {
            return Err(CommitmentError::InvalidPhoneNumber(raw.to_string()));
        }
        Ok(Self(digits))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for PhoneNumber {
    type Error = CommitmentError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<PhoneNumber> for String {
    fn from(value: PhoneNumber) -> Self {
        value.0
    }
}

impl fmt::Display for PhoneNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "+{}", self.0)
    }
}

/// Maximum length of a GSM/Vonage alphanumeric SMS sender ID (e.g. `"Vonage APIs"`, `"Pledge"`).
pub const MAX_ALPHANUMERIC_SENDER_CHARS: usize = 11;

/// Validated outbound SMS sender: either a numeric E.164 `PhoneNumber` (supports 2-way SMS)
/// or a 1..=11 character alphanumeric sender ID (1-way outbound, e.g. `"Vonage APIs"` or `"Pledge"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum SmsSender {
    Phone(PhoneNumber),
    Alphanumeric(String),
}

impl SmsSender {
    pub fn parse(raw: &str) -> Result<Self, CommitmentError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(CommitmentError::InvalidSmsSender(raw.to_string()));
        }

        // If input contains only phone formatting chars (+, digits, spaces, dashes, parens), parse as PhoneNumber.
        let looks_numeric = trimmed
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | ' ' | '(' | ')'));
        if looks_numeric {
            return PhoneNumber::parse(trimmed)
                .map(Self::Phone)
                .map_err(|_| CommitmentError::InvalidSmsSender(raw.to_string()));
        }

        let valid_alnum = trimmed.len() <= MAX_ALPHANUMERIC_SENDER_CHARS
            && trimmed
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == ' ');
        if valid_alnum {
            Ok(Self::Alphanumeric(trimmed.to_string()))
        } else {
            Err(CommitmentError::InvalidSmsSender(raw.to_string()))
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Phone(p) => p.as_str(),
            Self::Alphanumeric(s) => s.as_str(),
        }
    }
}

impl TryFrom<String> for SmsSender {
    type Error = CommitmentError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<SmsSender> for String {
    fn from(value: SmsSender) -> Self {
        match value {
            SmsSender::Phone(p) => p.into(),
            SmsSender::Alphanumeric(s) => s,
        }
    }
}

impl fmt::Display for SmsSender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Short, SMS-friendly commitment identifier (always normalized to `C-<UPPER_ALNUM>`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CommitmentId(String);

impl CommitmentId {
    #[must_use]
    pub fn generate() -> Self {
        let raw = Uuid::new_v4().simple().to_string();
        let short = raw[..4].to_ascii_uppercase();
        Self(format!("C-{short}"))
    }

    pub fn parse(raw: &str) -> Result<Self, CommitmentError> {
        let trimmed = raw.trim().trim_start_matches('#').to_ascii_uppercase();
        let suffix = trimmed.strip_prefix("C-").unwrap_or(&trimmed);
        if suffix.is_empty() || !suffix.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(CommitmentError::InvalidCommitmentId(raw.to_string()));
        }
        Ok(Self(format!("C-{suffix}")))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for CommitmentId {
    type Error = CommitmentError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<CommitmentId> for String {
    fn from(value: CommitmentId) -> Self {
        value.0
    }
}

impl fmt::Display for CommitmentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Named, validated time interval `[promised_at, due_at]` guaranteeing `due_at >= promised_at`.
///
/// Replaces anonymous `(DateTime<Utc>, DateTime<Utc>)` intervals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitmentWindow {
    promised_at: DateTime<Utc>,
    due_at: DateTime<Utc>,
}

impl CommitmentWindow {
    pub fn new(promised_at: DateTime<Utc>, due_at: DateTime<Utc>) -> Result<Self, CommitmentError> {
        if due_at < promised_at {
            return Err(CommitmentError::InvertedWindow {
                promised_at,
                due_at,
            });
        }
        Ok(Self {
            promised_at,
            due_at,
        })
    }

    #[must_use]
    pub const fn promised_at(&self) -> DateTime<Utc> {
        self.promised_at
    }

    #[must_use]
    pub const fn due_at(&self) -> DateTime<Utc> {
        self.due_at
    }

    #[must_use]
    pub fn span(&self) -> Duration {
        self.due_at.signed_duration_since(self.promised_at)
    }

    #[must_use]
    pub fn is_overdue_at(&self, now: DateTime<Utc>) -> bool {
        now > self.due_at
    }
}

/// Observed outcome of a previously recorded commitment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum OutcomeStatus {
    Open,
    DeliveredOnTime,
    DeliveredLate { note: Option<OutcomeNote> },
    DeliveredWithRework { note: Option<OutcomeNote> },
    Missed { note: Option<OutcomeNote> },
    Cancelled,
}

impl OutcomeStatus {
    #[must_use]
    pub fn is_closed(&self) -> bool {
        !matches!(self, Self::Open)
    }

    #[must_use]
    pub fn summary(&self) -> String {
        match self {
            Self::Open => "open".to_string(),
            Self::DeliveredOnTime => "delivered on time, accepted quality".to_string(),
            Self::DeliveredLate { note: Some(n) } => format!("delivered late ({n})"),
            Self::DeliveredLate { note: None } => "delivered late".to_string(),
            Self::DeliveredWithRework { note: Some(n) } => {
                format!("delivered with quality rework ({n})")
            }
            Self::DeliveredWithRework { note: None } => "delivered with quality rework".to_string(),
            Self::Missed { note: Some(n) } => format!("missed/forgotten ({n})"),
            Self::Missed { note: None } => "missed/forgotten".to_string(),
            Self::Cancelled => "cancelled".to_string(),
        }
    }
}

/// A commitment captured in the organizational ledger, preserving the original promise
/// and structured operational metadata (`responsible`, `counterparty`, `logged_by`)
/// even when the local prediction model operates on fewer, de-identified features.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitmentRecord {
    pub id: CommitmentId,
    #[serde(default)]
    pub org_id: Option<OrgId>,
    pub owner_phone: PhoneNumber,
    #[serde(default)]
    pub responsible: Option<OwnerName>,
    #[serde(default)]
    pub counterparty: Option<CounterpartyName>,
    #[serde(default)]
    pub logged_by: Option<DisplayName>,
    pub proposal: ProposalText,
    pub predicted_likelihood: Likelihood,
    pub created_at: DateTime<Utc>,
    pub observed_at: Option<DateTime<Utc>>,
    pub outcome: OutcomeStatus,
}

/// An anonymized, labeled learning trace exported from a closed commitment
/// for continuous calibration and local `Qwen3.5-4B` retraining via Distil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearningTrace {
    pub commitment_id: CommitmentId,
    pub proposal: ProposalText,
    pub predicted_likelihood: Likelihood,
    pub observed_outcome: OutcomeStatus,
    pub delivered_as_promised: bool,
    pub created_at: DateTime<Utc>,
    pub observed_at: DateTime<Utc>,
}

impl CommitmentRecord {
    /// Converts a closed commitment into a `LearningTrace` (returns `None` if still `Open` or `Cancelled`).
    #[must_use]
    pub fn to_learning_trace(&self) -> Option<LearningTrace> {
        let observed_at = self.observed_at?;
        match &self.outcome {
            OutcomeStatus::Open | OutcomeStatus::Cancelled => None,
            OutcomeStatus::DeliveredOnTime => Some(LearningTrace {
                commitment_id: self.id.clone(),
                proposal: self.proposal.clone(),
                predicted_likelihood: self.predicted_likelihood,
                observed_outcome: self.outcome.clone(),
                delivered_as_promised: true,
                created_at: self.created_at,
                observed_at,
            }),
            OutcomeStatus::DeliveredLate { .. }
            | OutcomeStatus::DeliveredWithRework { .. }
            | OutcomeStatus::Missed { .. } => Some(LearningTrace {
                commitment_id: self.id.clone(),
                proposal: self.proposal.clone(),
                predicted_likelihood: self.predicted_likelihood,
                observed_outcome: self.outcome.clone(),
                delivered_as_promised: false,
                created_at: self.created_at,
                observed_at,
            }),
        }
    }
}
