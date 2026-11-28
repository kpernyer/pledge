use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    AdjustmentChoice, ClarificationRound, CommitmentId, Forecast, OutcomeNote, PhoneNumber,
    ProposalText,
};

/// Per-phone-number SMS session state machine supporting forgiving 2–3 turn clarification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub phone: PhoneNumber,
    pub state: SessionState,
    pub updated_at: DateTime<Utc>,
}

impl Session {
    #[must_use]
    pub fn new(phone: PhoneNumber, now: DateTime<Utc>) -> Self {
        Self {
            phone,
            state: SessionState::Idle,
            updated_at: now,
        }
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
            "STATUS" | "LIST" | "OPEN" => return Self::Status,
            "HELP" | "?" => return Self::Help,
            "ADJUST" | "1" => return Self::ApplyAdjustment(AdjustmentChoice::FIRST),
            _ => {}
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

/// Guards outcome commands (`DONE`, `LATE`, `MISSED`) so natural phrases like
/// `"done by November 30"` are not misparsed as a commitment ID (`C-BY`).
fn looks_like_sms_commitment_id(token: &str) -> bool {
    let trimmed = token.trim();
    if trimmed.starts_with('#') || trimmed.starts_with("C-") || trimmed.starts_with("c-") {
        return true;
    }
    trimmed.chars().any(|c| c.is_ascii_digit())
}
