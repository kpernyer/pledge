use std::fmt;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{PhoneNumber, PrimitiveError};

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
