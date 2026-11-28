use std::fmt;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    AdjustmentChoice, ClarificationRound, CommitmentId, DialogContext, DisplayName, Forecast,
    OrgId, OrgName, OutcomeNote, PhoneNumber, PrimitiveError, ProposalText,
};

/// Inactivity window after which a pending SMS draft is treated as belonging to a previous session
/// so Pledge acknowledges it instead of silently merging a new unrelated message onto it.
pub const STALE_SESSION_MINUTES: i64 = 10;
/// Maximum number of parked live topics kept per phone number.
pub const MAX_PARKED_TOPICS: usize = 5;
/// Maximum length of a short topic label in characters.
pub const MAX_TOPIC_LABEL_CHARS: usize = 60;

/// Short human-readable label for a live/parked SMS topic (e.g. `"Oslo Bank"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TopicLabel(String);

impl TopicLabel {
    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(PrimitiveError::Empty {
                field: "topic_label",
            });
        }
        let bounded: String = trimmed.chars().take(MAX_TOPIC_LABEL_CHARS).collect();
        Ok(Self(bounded))
    }

    /// Derives a concise topic label from a proposal (preferring the receiving party if present).
    #[must_use]
    pub fn from_proposal(proposal: &ProposalText) -> Self {
        if let Some(party) = DialogContext::extract_counterparty(proposal) {
            return Self(party.as_str().chars().take(MAX_TOPIC_LABEL_CHARS).collect());
        }
        let words: Vec<&str> = proposal.as_str().split_whitespace().take(4).collect();
        let fallback = words.join(" ");
        Self::parse(&fallback).unwrap_or_else(|_| Self("Pending draft".to_string()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for TopicLabel {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<TopicLabel> for String {
    fn from(value: TopicLabel) -> Self {
        value.0
    }
}

impl fmt::Display for TopicLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A paused live topic stored alongside the active SMS thread so multiple topics stay alive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParkedTopic {
    pub label: TopicLabel,
    pub state: SessionState,
    pub updated_at: DateTime<Utc>,
}

/// Per-phone-number SMS session state machine supporting multi-topic persistence
/// and forgiving 2–3 turn clarification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub phone: PhoneNumber,
    pub state: SessionState,
    #[serde(default)]
    pub parked_topics: Vec<ParkedTopic>,
    pub updated_at: DateTime<Utc>,
}

impl Session {
    #[must_use]
    pub fn new(phone: PhoneNumber, now: DateTime<Utc>) -> Self {
        Self {
            phone,
            state: SessionState::Idle,
            parked_topics: Vec::new(),
            updated_at: now,
        }
    }

    /// Returns `true` when the active topic has a pending draft/confirmation older than `STALE_SESSION_MINUTES`.
    #[must_use]
    pub fn is_stale_at(&self, now: DateTime<Utc>) -> bool {
        !matches!(self.state, SessionState::Idle)
            && now.signed_duration_since(self.updated_at)
                >= Duration::minutes(STALE_SESSION_MINUTES)
    }

    /// Parks the currently active non-idle state into `parked_topics` and resets `self.state` to `Idle`.
    pub fn park_active(&mut self, now: DateTime<Utc>) -> Option<TopicLabel> {
        let active = std::mem::replace(&mut self.state, SessionState::Idle);
        let proposal = match &active {
            SessionState::Clarifying { draft, .. } => draft,
            SessionState::AwaitingConfirmation { proposal, .. } => proposal,
            SessionState::Idle => return None,
        };
        let label = TopicLabel::from_proposal(proposal);
        self.parked_topics
            .retain(|t| !t.label.as_str().eq_ignore_ascii_case(label.as_str()));
        self.parked_topics.insert(
            0,
            ParkedTopic {
                label: label.clone(),
                state: active,
                updated_at: now,
            },
        );
        self.parked_topics.truncate(MAX_PARKED_TOPICS);
        Some(label)
    }

    /// If `incoming` explicitly references a parked topic label, swaps it into `self.state`
    /// (parking any currently active topic) and returns the resumed topic label.
    pub fn resume_matching_parked(
        &mut self,
        incoming: &ProposalText,
        now: DateTime<Utc>,
    ) -> Option<TopicLabel> {
        let lower = incoming.as_str().to_ascii_lowercase();
        let idx = self.parked_topics.iter().position(|t| {
            let lbl = t.label.as_str().to_ascii_lowercase();
            lbl.len() >= 3 && lower.contains(&lbl)
        })?;
        let resumed = self.parked_topics.remove(idx);
        let _ = self.park_active(now);
        self.state = resumed.state;
        self.updated_at = now;
        Some(resumed.label)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionState {
    Idle,
    /// User sent an incomplete commitment; Pledge preserves the draft and asks for missing details
    /// across up to 3 forgiving turns (`ClarificationRound`).
    Clarifying {
        draft: ProposalText,
        round: ClarificationRound,
        last_forecast: Forecast,
    },
    AwaitingConfirmation {
        proposal: ProposalText,
        forecast: Forecast,
    },
}

/// Parsed intent of an incoming SMS message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Empty,
    Confirm,
    ApplyAdjustment(AdjustmentChoice),
    Cancel,
    Status,
    Help,
    OptOut,
    OptIn,
    CreateOrg {
        org_name: OrgName,
        display_name: DisplayName,
    },
    JoinOrg {
        org_id: OrgId,
        display_name: DisplayName,
    },
    /// Vonage Messages Sandbox onboarding phrase (e.g. `"Join robin clip"`) forwarded to our webhook.
    SandboxJoin,
    RecordDone {
        id: CommitmentId,
    },
    RecordLate {
        id: CommitmentId,
        note: Option<OutcomeNote>,
    },
    RecordMissed {
        id: CommitmentId,
        note: Option<OutcomeNote>,
    },
    Proposal(ProposalText),
    ProposalTooLong,
}

impl Command {
    /// Total parser from raw inbound SMS text into a strongly-typed `Command`. Never panics.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::Empty;
        }

        let upper = trimmed.to_ascii_uppercase();
        match upper.as_str() {
            "YES" | "Y" | "COMMIT" | "LOCK" | "CONFIRM" | "KEEP" => return Self::Confirm,
            "NO" | "N" | "CANCEL" | "DROP" | "ABORT" => return Self::Cancel,
            "STATUS" | "LIST" | "OPEN" | "TOPICS" | "DRAFTS" => return Self::Status,
            "HELP" | "?" => return Self::Help,
            "STOP" | "UNSUBSCRIBE" => return Self::OptOut,
            "START" | "RESUME" => return Self::OptIn,
            "ADJUST" | "1" => return Self::ApplyAdjustment(AdjustmentChoice::FIRST),
            _ => {}
        }

        if looks_like_status_question(trimmed) {
            return Self::Status;
        }

        if let Ok(num) = upper.parse::<u8>()
            && let Ok(choice) = AdjustmentChoice::new(num)
        {
            return Self::ApplyAdjustment(choice);
        }

        let mut parts = trimmed.splitn(3, char::is_whitespace);
        let verb = parts.next().unwrap_or_default().to_ascii_uppercase();
        if verb == "ADJUST"
            && let Some(arg) = parts.next()
            && parts.next().is_none()
            && let Ok(num) = arg.parse::<u8>()
            && let Ok(choice) = AdjustmentChoice::new(num)
        {
            return Self::ApplyAdjustment(choice);
        }

        let mut parts = trimmed.splitn(3, char::is_whitespace);
        let verb = parts.next().unwrap_or_default().to_ascii_uppercase();
        if verb == "JOIN"
            && let Some(org_tok) = parts.next()
            && let Some(name_rest) = parts.next()
        {
            if looks_like_org_id(org_tok)
                && let Ok(org_id) = OrgId::parse(org_tok)
                && let Ok(display_name) = DisplayName::parse(name_rest)
            {
                return Self::JoinOrg {
                    org_id,
                    display_name,
                };
            }
            // Vonage Sandbox forwards `"Join <word1> <word2>"` to the webhook right after setup.
            if !name_rest.contains(char::is_whitespace) {
                return Self::SandboxJoin;
            }
        }

        if verb == "CREATE"
            && let Some(rest) = trimmed.get(6..).map(str::trim)
            && let Some((org_raw, name_raw)) = rest.split_once('|')
            && let Ok(org_name) = OrgName::parse(org_raw)
            && let Ok(display_name) = DisplayName::parse(name_raw)
        {
            return Self::CreateOrg {
                org_name,
                display_name,
            };
        }

        let mut parts = trimmed.splitn(3, char::is_whitespace);
        let verb = parts.next().unwrap_or_default().to_ascii_uppercase();
        if let Some(id_token) = parts.next()
            && looks_like_sms_commitment_id(id_token)
            && let Ok(id) = CommitmentId::parse(id_token)
        {
            let note = parts.next().and_then(|s| OutcomeNote::parse(s).ok());
            match verb.as_str() {
                "DONE" | "DELIVERED" => return Self::RecordDone { id },
                "LATE" => return Self::RecordLate { id, note },
                "MISSED" | "FAIL" | "FAILED" => return Self::RecordMissed { id, note },
                _ => {}
            }
        }

        match ProposalText::parse(trimmed) {
            Ok(proposal) => Self::Proposal(proposal),
            Err(_) => Self::ProposalTooLong,
        }
    }
}

/// Guards `JOIN` so Vonage Sandbox passphrases like `"Join robin clip"` are not
/// misparsed as `ORG-ROBIN`.
fn looks_like_org_id(token: &str) -> bool {
    let trimmed = token.trim();
    trimmed.starts_with("ORG-")
        || trimmed.starts_with("org-")
        || trimmed.chars().any(|c| c.is_ascii_digit())
}

/// Guards outcome commands (`DONE`, `LATE`, `MISSED`) so natural phrases like
/// `"done by November 30"` are not misparsed as a commitment ID (`C-BY`).
fn looks_like_sms_commitment_id(token: &str) -> bool {
    let trimmed = token.trim();
    if trimmed.starts_with('#') || trimmed.starts_with("C-") || trimmed.starts_with("c-") {
        return true;
    }
    trimmed.chars().any(|c| c.is_ascii_digit())
}

/// Recognizes natural-language status/memory questions (e.g., `"What is cooking?"`,
/// `"What commitments have I made recently"`) so they are answered from storage rather
/// than glued onto an active commitment draft.
fn looks_like_status_question(raw: &str) -> bool {
    let lower = raw
        .trim()
        .trim_end_matches(['?', '!', '.'])
        .to_ascii_lowercase();
    if lower.is_empty() || lower.split_whitespace().count() > 12 {
        return false;
    }

    let direct_phrases = [
        "what is cooking",
        "what's cooking",
        "whats cooking",
        "what's open",
        "what is open",
        "what's pending",
        "what is pending",
        "anything pending",
        "anything open",
        "my commitments",
        "show commitments",
        "show my commitments",
        "list commitments",
        "list my commitments",
        "open commitments",
        "recent commitments",
        "active topics",
        "open topics",
        "my drafts",
    ];
    if direct_phrases.iter().any(|p| lower == *p) {
        return true;
    }

    let starts_like_question = lower.starts_with("what ")
        || lower.starts_with("what's ")
        || lower.starts_with("whats ")
        || lower.starts_with("which ")
        || lower.starts_with("show ")
        || lower.starts_with("list ")
        || lower.starts_with("do i have ")
        || lower.starts_with("do we have ");

    let mentions_ledger = lower.contains("commitment")
        || lower.contains("promise")
        || lower.contains("draft")
        || lower.contains("topic")
        || lower.contains("pending")
        || lower.contains("on my plate")
        || lower.contains("cooking");

    starts_like_question && mentions_ledger
}
