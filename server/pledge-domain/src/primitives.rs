use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Maximum length of a commitment proposal text in characters.
pub const MAX_PROPOSAL_CHARS: usize = 2_000;
/// Maximum length of an open-world search query in characters (matches Tavily `<400` char limit).
pub const MAX_SEARCH_QUERY_CHARS: usize = 400;
/// Exact number of ASCII digits in a 2FA OTP verification code.
pub const OTP_CODE_DIGITS: usize = 6;
/// Maximum allowed verification attempts for a single 2FA OTP challenge.
pub const MAX_OTP_ATTEMPTS: u8 = 3;
/// Maximum length of an outcome note in characters.
pub const MAX_NOTE_CHARS: usize = 500;
/// Maximum length of an outbound SMS body in characters (multi-segment safe cap).
pub const MAX_SMS_CHARS: usize = 1_600;
/// Maximum number of prior commitment outcomes supported by the model contract (`model/training/scope.md`).
pub const MAX_HISTORY_ITEMS: usize = 5;
/// Maximum number of forgiving clarification rounds before gracefully resetting to `Idle`.
pub const MAX_CLARIFICATION_ROUNDS: u8 = 3;
/// Maximum number of numbered adjustment choices offered in a single SMS reply.
pub const MAX_ADJUSTMENT_CHOICES: u8 = 3;
/// Minimum allowed HTTP request timeout in seconds.
pub const MIN_TIMEOUT_SECS: u64 = 1;
/// Maximum allowed HTTP request timeout in seconds.
pub const MAX_TIMEOUT_SECS: u64 = 300;

#[derive(Debug, Error, Clone, PartialEq)]
pub enum PrimitiveError {
    #[error("{field} must not be empty or whitespace-only")]
    Empty { field: &'static str },
    #[error("{field} length {actual} exceeds maximum {max} characters")]
    TooLong {
        field: &'static str,
        actual: usize,
        max: usize,
    },
    #[error("invalid endpoint URL (must start with http:// or https:// and include a host): {0}")]
    InvalidEndpointUrl(String),
    #[error("history limit {0} out of range (expected 1..={MAX_HISTORY_ITEMS})")]
    InvalidHistoryLimit(usize),
    #[error("clarification round {0} out of range (expected 1..={MAX_CLARIFICATION_ROUNDS})")]
    InvalidClarificationRound(u8),
    #[error("adjustment choice {0} out of range (expected 1..={MAX_ADJUSTMENT_CHOICES})")]
    InvalidAdjustmentChoice(u8),
    #[error(
        "request timeout {0:?} out of range (expected {MIN_TIMEOUT_SECS}s..={MAX_TIMEOUT_SECS}s)"
    )]
    InvalidTimeout(Duration),
    #[error("sampling temperature {0} out of range (expected finite 0.0..=2.0)")]
    InvalidTemperature(f32),
    #[error("HTTP status code {0} out of valid range (100..=599)")]
    InvalidHttpStatus(u16),
    #[error(
        "invalid organisation ID (expected 1..=24 alphanumeric chars, optional ORG- prefix): {0}"
    )]
    InvalidOrgId(String),
    #[error("invalid user ID (expected 1..=24 alphanumeric chars, optional USR- prefix): {0}")]
    InvalidUserId(String),
    #[error("poll interval {0}s out of range (expected 1..=60s)")]
    InvalidPollInterval(u64),
    #[error("invalid 2FA OTP code (expected exactly {OTP_CODE_DIGITS} ASCII digits): {0}")]
    InvalidOtpCode(String),
    #[error("OTP attempt budget {0} out of range (expected 1..={MAX_OTP_ATTEMPTS})")]
    InvalidOtpAttemptBudget(u8),
    #[error(
        "invalid verification window: expires_at ({expires_at}) must be strictly after issued_at ({issued_at})"
    )]
    InvalidVerificationWindow {
        issued_at: String,
        expires_at: String,
    },
}

fn parse_bounded_text(
    raw: &str,
    field: &'static str,
    max_chars: usize,
) -> Result<String, PrimitiveError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(PrimitiveError::Empty { field });
    }
    let count = trimmed.chars().count();
    if count > max_chars {
        return Err(PrimitiveError::TooLong {
            field,
            actual: count,
            max: max_chars,
        });
    }
    Ok(trimmed.to_string())
}

/// Validated, non-empty commitment proposal text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProposalText(String);

impl ProposalText {
    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        parse_bounded_text(raw, "proposal", MAX_PROPOSAL_CHARS).map(Self)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Combines an existing draft proposal with a user's follow-up clarification or tweak.
    pub fn merge_clarification(&self, addition: &Self) -> Result<Self, PrimitiveError> {
        let base = self.0.trim_end_matches('.');
        let combined = format!("{base}. {}", addition.0);
        Self::parse(&combined)
    }

    /// Applies a model-suggested adjustment onto an existing proposal before re-forecasting.
    pub fn apply_adjustment(&self, adjustment: &crate::Adjustment) -> Result<Self, PrimitiveError> {
        let combined = format!("{} | Adjustment: {}", self.0, adjustment.as_str());
        Self::parse(&combined)
    }
}

impl TryFrom<String> for ProposalText {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<ProposalText> for String {
    fn from(value: ProposalText) -> Self {
        value.0
    }
}

impl fmt::Display for ProposalText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validated, non-empty outcome note attached to a late, missed, or reworked commitment.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct OutcomeNote(String);

impl OutcomeNote {
    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        parse_bounded_text(raw, "outcome_note", MAX_NOTE_CHARS).map(Self)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for OutcomeNote {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<OutcomeNote> for String {
    fn from(value: OutcomeNote) -> Self {
        value.0
    }
}

impl fmt::Display for OutcomeNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validated outbound SMS body (non-empty, bounded for multi-segment SMS safety).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SmsBody(String);

impl SmsBody {
    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        parse_bounded_text(raw, "sms_body", MAX_SMS_CHARS).map(Self)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SmsBody {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<SmsBody> for String {
    fn from(value: SmsBody) -> Self {
        value.0
    }
}

impl fmt::Display for SmsBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validated HTTP(S) base endpoint URL (normalized without trailing slash).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct EndpointUrl(String);

impl EndpointUrl {
    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        let trimmed = raw.trim().trim_end_matches('/');
        let rest = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .ok_or_else(|| PrimitiveError::InvalidEndpointUrl(raw.to_string()))?;

        let host = rest.split('/').next().unwrap_or_default();
        if host.is_empty() || host.chars().any(char::is_whitespace) {
            return Err(PrimitiveError::InvalidEndpointUrl(raw.to_string()));
        }

        Ok(Self(trimmed.to_string()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Joins a relative path (e.g. `"/v1/messages"`) onto this normalized base URL.
    #[must_use]
    pub fn join_path(&self, path: &str) -> String {
        let suffix = path.trim_start_matches('/');
        format!("{}/{suffix}", self.0)
    }
}

impl TryFrom<String> for EndpointUrl {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<EndpointUrl> for String {
    fn from(value: EndpointUrl) -> Self {
        value.0
    }
}

impl fmt::Display for EndpointUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validated local model identifier (e.g. `qwen3.5-4b-commitment`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ModelName(String);

impl ModelName {
    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        parse_bounded_text(raw, "model_name", 200).map(Self)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ModelName {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<ModelName> for String {
    fn from(value: ModelName) -> Self {
        value.0
    }
}

impl fmt::Display for ModelName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validated provider message identifier returned by Vonage or a simulator transport.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProviderMessageId(String);

impl ProviderMessageId {
    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        parse_bounded_text(raw, "provider_message_id", 128).map(Self)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ProviderMessageId {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<ProviderMessageId> for String {
    fn from(value: ProviderMessageId) -> Self {
        value.0
    }
}

impl fmt::Display for ProviderMessageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Bounded count of prior commitment outcomes (`1..=5`, matching `model/training/scope.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct HistoryLimit(usize);

impl HistoryLimit {
    pub const MAX: Self = Self(MAX_HISTORY_ITEMS);

    pub fn new(count: usize) -> Result<Self, PrimitiveError> {
        if (1..=MAX_HISTORY_ITEMS).contains(&count) {
            Ok(Self(count))
        } else {
            Err(PrimitiveError::InvalidHistoryLimit(count))
        }
    }

    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}

/// Bounded, non-zero HTTP request timeout (`1s..=300s`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestTimeout(Duration);

impl RequestTimeout {
    pub const DEFAULT_MODEL: Self = Self(Duration::from_secs(30));
    pub const DEFAULT_TRANSPORT: Self = Self(Duration::from_secs(15));

    pub fn from_duration(duration: Duration) -> Result<Self, PrimitiveError> {
        let min = Duration::from_secs(MIN_TIMEOUT_SECS);
        let max = Duration::from_secs(MAX_TIMEOUT_SECS);
        if duration >= min && duration <= max {
            Ok(Self(duration))
        } else {
            Err(PrimitiveError::InvalidTimeout(duration))
        }
    }

    #[must_use]
    pub const fn as_duration(self) -> Duration {
        self.0
    }
}

/// Validated LLM sampling temperature (`0.0..=2.0`).
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct SamplingTemperature(f32);

impl SamplingTemperature {
    pub const DETERMINISTIC: Self = Self(0.0);

    pub fn new(value: f32) -> Result<Self, PrimitiveError> {
        if value.is_finite() && (0.0..=2.0).contains(&value) {
            Ok(Self(value))
        } else {
            Err(PrimitiveError::InvalidTemperature(value))
        }
    }

    #[must_use]
    pub const fn get(self) -> f32 {
        self.0
    }
}

/// Bounded clarification turn counter (`1..=3`) for forgiving multi-turn SMS dialogs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct ClarificationRound(u8);

impl ClarificationRound {
    pub const FIRST: Self = Self(1);
    pub const MAX: Self = Self(MAX_CLARIFICATION_ROUNDS);

    pub fn new(round: u8) -> Result<Self, PrimitiveError> {
        if (1..=MAX_CLARIFICATION_ROUNDS).contains(&round) {
            Ok(Self(round))
        } else {
            Err(PrimitiveError::InvalidClarificationRound(round))
        }
    }

    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }

    /// Advances to the next clarification round, or returns `None` if already at `MAX`.
    #[must_use]
    pub const fn next(self) -> Option<Self> {
        if self.0 < MAX_CLARIFICATION_ROUNDS {
            Some(Self(self.0 + 1))
        } else {
            None
        }
    }
}

impl TryFrom<u8> for ClarificationRound {
    type Error = PrimitiveError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<ClarificationRound> for u8 {
    fn from(value: ClarificationRound) -> Self {
        value.0
    }
}

/// Bounded 1-based adjustment selection (`1..=3`) for one-tap SMS steering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct AdjustmentChoice(u8);

impl AdjustmentChoice {
    pub const FIRST: Self = Self(1);

    pub fn new(choice: u8) -> Result<Self, PrimitiveError> {
        if (1..=MAX_ADJUSTMENT_CHOICES).contains(&choice) {
            Ok(Self(choice))
        } else {
            Err(PrimitiveError::InvalidAdjustmentChoice(choice))
        }
    }

    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }

    /// Zero-based index into `Forecast::recommended_adjustments()`.
    #[must_use]
    pub const fn as_index(self) -> usize {
        (self.0 - 1) as usize
    }
}

impl TryFrom<u8> for AdjustmentChoice {
    type Error = PrimitiveError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<AdjustmentChoice> for u8 {
    fn from(value: AdjustmentChoice) -> Self {
        value.0
    }
}

impl fmt::Display for AdjustmentChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Validated HTTP status code (`100..=599`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HttpStatusCode(u16);

impl HttpStatusCode {
    pub fn new(code: u16) -> Result<Self, PrimitiveError> {
        if (100..=599).contains(&code) {
            Ok(Self(code))
        } else {
            Err(PrimitiveError::InvalidHttpStatus(code))
        }
    }

    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

impl fmt::Display for HttpStatusCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Validated open-world search query (`1..=400` characters, aligned with Tavily Search API).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SearchQuery(String);

impl SearchQuery {
    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        parse_bounded_text(raw, "search_query", MAX_SEARCH_QUERY_CHARS).map(Self)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SearchQuery {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<SearchQuery> for String {
    fn from(value: SearchQuery) -> Self {
        value.0
    }
}

impl fmt::Display for SearchQuery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validated 6-digit 2FA OTP verification code (`000000..=999999`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct OtpCode(String);

impl OtpCode {
    /// Generates a fresh 6-digit OTP code from CSPRNG-backed `UUIDv4` entropy.
    #[must_use]
    pub fn generate() -> Self {
        let code = u32::try_from(Uuid::new_v4().as_u128() % 1_000_000).unwrap_or_default();
        Self(format!("{code:06}"))
    }

    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        let trimmed = raw.trim();
        if trimmed.len() != OTP_CODE_DIGITS || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
            return Err(PrimitiveError::InvalidOtpCode(raw.to_string()));
        }
        Ok(Self(trimmed.to_string()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Constant-time 6-byte equality check to avoid timing side-channels.
    #[must_use]
    pub fn verify_constant_time(&self, candidate: &Self) -> bool {
        let mut diff = 0_u8;
        for (a, b) in self.0.bytes().zip(candidate.0.bytes()) {
            diff |= a ^ b;
        }
        diff == 0
    }
}

impl TryFrom<String> for OtpCode {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<OtpCode> for String {
    fn from(value: OtpCode) -> Self {
        value.0
    }
}

impl fmt::Display for OtpCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validated 2FA verification request identifier returned by Vonage Verify v2 or local OTP sessions.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct VerifyRequestId(String);

impl VerifyRequestId {
    #[must_use]
    pub fn generate() -> Self {
        let raw = Uuid::new_v4().simple().to_string();
        Self(format!("vrf-{}", &raw[..12]))
    }

    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        parse_bounded_text(raw, "verify_request_id", 128).map(Self)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for VerifyRequestId {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<VerifyRequestId> for String {
    fn from(value: VerifyRequestId) -> Self {
        value.0
    }
}

impl fmt::Display for VerifyRequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Bounded remaining verification attempt budget (`0..=3`) for a 2FA challenge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OtpAttemptBudget(u8);

impl OtpAttemptBudget {
    pub const INITIAL: Self = Self(MAX_OTP_ATTEMPTS);

    pub fn new(remaining: u8) -> Result<Self, PrimitiveError> {
        if (1..=MAX_OTP_ATTEMPTS).contains(&remaining) {
            Ok(Self(remaining))
        } else {
            Err(PrimitiveError::InvalidOtpAttemptBudget(remaining))
        }
    }

    #[must_use]
    pub const fn remaining(self) -> u8 {
        self.0
    }

    #[must_use]
    pub const fn is_exhausted(self) -> bool {
        self.0 == 0
    }

    /// Consumes one verification attempt, returning `true` if an attempt was available.
    pub fn consume_one(&mut self) -> bool {
        if self.0 == 0 {
            false
        } else {
            self.0 -= 1;
            true
        }
    }
}
