use std::fmt;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    CommitmentRecord, OtpAttemptBudget, OtpCode, PhoneNumber, PrimitiveError, VerifyRequestId,
};

/// Maximum length of an organisation display name in characters.
pub const MAX_ORG_NAME_CHARS: usize = 80;
/// Maximum length of a user display name in characters.
pub const MAX_DISPLAY_NAME_CHARS: usize = 60;

/// Validated organisation identifier (always normalized to `ORG-<UPPER_ALNUM>`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct OrgId(String);

impl OrgId {
    #[must_use]
    pub fn generate() -> Self {
        let raw = Uuid::new_v4().simple().to_string();
        let short = raw[..4].to_ascii_uppercase();
        Self(format!("ORG-{short}"))
    }

    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        let trimmed = raw.trim().to_ascii_uppercase();
        let suffix = trimmed.strip_prefix("ORG-").unwrap_or(&trimmed);
        if suffix.is_empty()
            || suffix.len() > 24
            || !suffix.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return Err(PrimitiveError::InvalidOrgId(raw.to_string()));
        }
        Ok(Self(format!("ORG-{suffix}")))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for OrgId {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<OrgId> for String {
    fn from(value: OrgId) -> Self {
        value.0
    }
}

impl fmt::Display for OrgId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validated non-empty organisation name (e.g. `"Acme Nordic"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct OrgName(String);

impl OrgName {
    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(PrimitiveError::Empty { field: "org_name" });
        }
        let len = trimmed.chars().count();
        if len > MAX_ORG_NAME_CHARS {
            return Err(PrimitiveError::TooLong {
                field: "org_name",
                actual: len,
                max: MAX_ORG_NAME_CHARS,
            });
        }
        Ok(Self(trimmed.to_string()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for OrgName {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<OrgName> for String {
    fn from(value: OrgName) -> Self {
        value.0
    }
}

impl fmt::Display for OrgName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validated user identifier (always normalized to `USR-<UPPER_ALNUM>`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct UserId(String);

impl UserId {
    #[must_use]
    pub fn generate() -> Self {
        let raw = Uuid::new_v4().simple().to_string();
        let short = raw[..6].to_ascii_uppercase();
        Self(format!("USR-{short}"))
    }

    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        let trimmed = raw.trim().to_ascii_uppercase();
        let suffix = trimmed.strip_prefix("USR-").unwrap_or(&trimmed);
        if suffix.is_empty()
            || suffix.len() > 24
            || !suffix.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return Err(PrimitiveError::InvalidUserId(raw.to_string()));
        }
        Ok(Self(format!("USR-{suffix}")))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for UserId {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<UserId> for String {
    fn from(value: UserId) -> Self {
        value.0
    }
}

impl fmt::Display for UserId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validated non-empty human display name for a user (e.g. `"Kenneth"`, `"Hans"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DisplayName(String);

impl DisplayName {
    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(PrimitiveError::Empty {
                field: "display_name",
            });
        }
        let len = trimmed.chars().count();
        if len > MAX_DISPLAY_NAME_CHARS {
            return Err(PrimitiveError::TooLong {
                field: "display_name",
                actual: len,
                max: MAX_DISPLAY_NAME_CHARS,
            });
        }
        Ok(Self(trimmed.to_string()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for DisplayName {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<DisplayName> for String {
    fn from(value: DisplayName) -> Self {
        value.0
    }
}

impl fmt::Display for DisplayName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An organisation sharing commitment memory and teammate context across multiple phones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Organisation {
    pub id: OrgId,
    pub name: OrgName,
    pub created_at: DateTime<Utc>,
}

/// A user belonging to an `Organisation`, uniquely identified by their E.164 `PhoneNumber`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    pub id: UserId,
    pub org_id: OrgId,
    pub phone: PhoneNumber,
    pub display_name: DisplayName,
    /// Timestamp when possession of `phone` was proven (e.g., via inbound Vonage webhook or Verify v2).
    pub verified_at: Option<DateTime<Utc>>,
    /// Messaging compliance opt-out flag (`STOP` / `START`).
    #[serde(default)]
    pub opted_out: bool,
    pub created_at: DateTime<Utc>,
}

/// Validated polling interval for live terminal views (`1..=60` seconds).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PollInterval(Duration);

impl PollInterval {
    pub const MIN_SECS: u64 = 1;
    pub const MAX_SECS: u64 = 60;
    pub const DEFAULT: Self = Self(Duration::from_secs(2));

    pub fn from_secs(secs: u64) -> Result<Self, PrimitiveError> {
        if !(Self::MIN_SECS..=Self::MAX_SECS).contains(&secs) {
            return Err(PrimitiveError::InvalidPollInterval(secs));
        }
        Ok(Self(Duration::from_secs(secs)))
    }

    #[must_use]
    pub const fn as_duration(self) -> Duration {
        self.0
    }
}

/// Aggregated commitment reliability and continuous-learning counts for an `Organisation`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrgStats {
    pub open_count: usize,
    pub closed_count: usize,
    pub on_time_count: usize,
    pub late_count: usize,
    pub missed_count: usize,
    pub learning_trace_count: usize,
}

impl OrgStats {
    /// Percentage of closed commitments delivered on time (`0..=100`), or `None` if none are closed yet.
    #[must_use]
    pub fn on_time_rate_pct(&self) -> Option<u8> {
        if self.closed_count == 0 {
            return None;
        }
        let pct = (self.on_time_count.saturating_mul(100)) / self.closed_count;
        u8::try_from(pct.min(100)).ok()
    }
}

/// Direction of a live server activity event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityDirection {
    Inbound,
    Outbound,
    System,
}

/// Source channel of a live server activity event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityChannel {
    VonageWebhook,
    CliChat,
    AdminApi,
}

/// A single live event captured by the server monitor and org view.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityEvent {
    pub timestamp: DateTime<Utc>,
    pub channel: ActivityChannel,
    pub direction: ActivityDirection,
    pub org_id: Option<OrgId>,
    pub phone: Option<PhoneNumber>,
    pub actor: Option<DisplayName>,
    pub summary: String,
}

/// Server-wide live monitor snapshot across all incoming and outgoing traffic.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorSnapshot {
    pub total_events: usize,
    pub events: Vec<ActivityEvent>,
}

/// Read-only live snapshot of a mini-organisation's members, open commitments, and learning memory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrgView {
    pub org: Organisation,
    pub users: Vec<User>,
    pub open_commitments: Vec<CommitmentRecord>,
    pub recent_closed: Vec<CommitmentRecord>,
    pub stats: OrgStats,
    #[serde(default)]
    pub recent_activity: Vec<ActivityEvent>,
}

/// Named, validated time interval during which a 2FA OTP challenge remains valid (`expires_at > issued_at`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationWindow {
    issued_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
}

impl VerificationWindow {
    pub const DEFAULT_TTL_SECS: i64 = 300;

    pub fn new(
        issued_at: DateTime<Utc>,
        expires_at: DateTime<Utc>,
    ) -> Result<Self, PrimitiveError> {
        if expires_at <= issued_at {
            return Err(PrimitiveError::InvalidVerificationWindow {
                issued_at: issued_at.to_rfc3339(),
                expires_at: expires_at.to_rfc3339(),
            });
        }
        Ok(Self {
            issued_at,
            expires_at,
        })
    }

    #[must_use]
    pub fn five_minutes_from(issued_at: DateTime<Utc>) -> Self {
        Self {
            issued_at,
            expires_at: issued_at + chrono::Duration::seconds(Self::DEFAULT_TTL_SECS),
        }
    }

    #[must_use]
    pub const fn issued_at(&self) -> DateTime<Utc> {
        self.issued_at
    }

    #[must_use]
    pub const fn expires_at(&self) -> DateTime<Utc> {
        self.expires_at
    }

    #[must_use]
    pub fn is_active_at(&self, now: DateTime<Utc>) -> bool {
        now >= self.issued_at && now <= self.expires_at
    }
}

/// Vonage API used to deliver the 2FA verification code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TwoFactorDeliveryMethod {
    /// Delivered via Vonage Verify v2 API (`POST /v2/verify`).
    VonageVerifyV2,
    /// Delivered via Vonage Messages API v1 (`POST /v1/messages`) / configured `Transport`.
    VonageMessagesOtp,
}

/// Server-side state for an active 2FA enrollment/login challenge.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingTwoFactorChallenge {
    pub request_id: VerifyRequestId,
    pub org_id: OrgId,
    pub phone: PhoneNumber,
    pub display_name: DisplayName,
    pub delivery: TwoFactorDeliveryMethod,
    pub expected_local_otp: Option<OtpCode>,
    pub window: VerificationWindow,
    pub attempts: OtpAttemptBudget,
}

/// Public receipt returned when a 2FA challenge is triggered (`Trigger` + `Delivery`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TwoFactorChallenge {
    pub request_id: VerifyRequestId,
    pub org_id: OrgId,
    pub phone: PhoneNumber,
    pub delivery: TwoFactorDeliveryMethod,
    pub expires_at: DateTime<Utc>,
}

/// Public outcome returned when a 2FA code is checked (`Verification` + `Result`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TwoFactorVerifyResult {
    pub access_granted: bool,
    pub reason: String,
    pub user: Option<User>,
}
