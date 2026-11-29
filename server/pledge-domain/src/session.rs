use std::fmt;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    AdjustmentChoice, ClarificationRound, CommitmentId, DialogContext, DisplayName, DraftRevision,
    Forecast, OrgId, OrgName, OtpCode, OutcomeNote, PhoneNumber, PrimitiveError, ProposalText,
    RevisionIndex, SearchQuery, ThreadId,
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

/// A paused live topic stored alongside the active SMS thread so multiple topics stay alive
/// with their own `ThreadId`, original message, and pre-commit `DraftRevision` sequence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParkedTopic {
    #[serde(default = "ThreadId::generate")]
    pub thread_id: ThreadId,
    pub label: TopicLabel,
    pub state: SessionState,
    #[serde(default)]
    pub original_draft: Option<ProposalText>,
    #[serde(default)]
    pub revisions: Vec<DraftRevision>,
    pub updated_at: DateTime<Utc>,
}

/// Per-phone-number SMS session state machine supporting multi-topic persistence,
/// stable per-topic `ThreadId` identity, and sequence-preserving draft revision capture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub phone: PhoneNumber,
    #[serde(default = "ThreadId::generate")]
    pub active_thread_id: ThreadId,
    pub state: SessionState,
    #[serde(default)]
    pub active_original_draft: Option<ProposalText>,
    #[serde(default)]
    pub active_revisions: Vec<DraftRevision>,
    #[serde(default)]
    pub parked_topics: Vec<ParkedTopic>,
    pub updated_at: DateTime<Utc>,
}

impl Session {
    #[must_use]
    pub fn new(phone: PhoneNumber, now: DateTime<Utc>) -> Self {
        Self {
            phone,
            active_thread_id: ThreadId::generate(),
            state: SessionState::Idle,
            active_original_draft: None,
            active_revisions: Vec::new(),
            parked_topics: Vec::new(),
            updated_at: now,
        }
    }

    /// Appends a newly evaluated in-scope candidate draft to the active thread's trajectory.
    pub fn push_active_revision(&mut self, mut revision: DraftRevision) {
        let next_idx = u16::try_from(self.active_revisions.len())
            .ok()
            .and_then(|n| RevisionIndex::new(n).ok())
            .unwrap_or(RevisionIndex::FIRST);
        revision.revision_index = next_idx;
        self.active_revisions.push(revision);
    }

    /// Resets the active thread to `Idle` with a fresh `ThreadId`, returning the completed
    /// `(ThreadId, Option<ProposalText>, Vec<DraftRevision>)` trajectory for persistence.
    pub fn take_active_trajectory(
        &mut self,
    ) -> (ThreadId, Option<ProposalText>, Vec<DraftRevision>) {
        let tid = std::mem::replace(&mut self.active_thread_id, ThreadId::generate());
        let orig = self.active_original_draft.take();
        let revs = std::mem::take(&mut self.active_revisions);
        self.state = SessionState::Idle;
        (tid, orig, revs)
    }

    /// Returns `true` when the active topic has a pending draft/confirmation older than `STALE_SESSION_MINUTES`.
    #[must_use]
    pub fn is_stale_at(&self, now: DateTime<Utc>) -> bool {
        !matches!(self.state, SessionState::Idle)
            && now.signed_duration_since(self.updated_at)
                >= Duration::minutes(STALE_SESSION_MINUTES)
    }

    /// Parks the currently active non-idle state into `parked_topics` and resets `self.state` to `Idle`
    /// with a fresh `ThreadId`.
    pub fn park_active(&mut self, now: DateTime<Utc>) -> Option<TopicLabel> {
        let active = std::mem::replace(&mut self.state, SessionState::Idle);
        let proposal = match &active {
            SessionState::Clarifying { draft, .. } => draft,
            SessionState::AwaitingConfirmation { proposal, .. } => proposal,
            SessionState::Idle => return None,
        };
        let thread_id = std::mem::replace(&mut self.active_thread_id, ThreadId::generate());
        let original_draft = self.active_original_draft.take();
        let revisions = std::mem::take(&mut self.active_revisions);

        let base = TopicLabel::from_proposal(proposal);
        let mut label = base.clone();
        let mut suffix = 2;
        while self
            .parked_topics
            .iter()
            .any(|t| t.label.as_str().eq_ignore_ascii_case(label.as_str()))
        {
            let stem: String = base
                .as_str()
                .chars()
                .take(MAX_TOPIC_LABEL_CHARS - 4)
                .collect();
            label = TopicLabel(format!("{stem} #{suffix}"));
            suffix += 1;
        }
        self.parked_topics.insert(
            0,
            ParkedTopic {
                thread_id,
                label: label.clone(),
                state: active,
                original_draft,
                revisions,
                updated_at: now,
            },
        );
        self.parked_topics.truncate(MAX_PARKED_TOPICS);
        Some(label)
    }

    /// Switch by an exact label or a unique set of label words, without changing the draft text.
    pub fn resume_named(&mut self, name: &str, now: DateTime<Utc>) -> Option<TopicLabel> {
        let needle = name.trim().to_lowercase();
        if needle.is_empty() {
            return None;
        }
        let exact = self
            .parked_topics
            .iter()
            .position(|t| t.label.as_str().eq_ignore_ascii_case(&needle));
        let idx = exact.or_else(|| {
            let mut matches = self.parked_topics.iter().enumerate().filter(|(_, t)| {
                let label = t.label.as_str().to_lowercase();
                needle
                    .split_whitespace()
                    .all(|word| label.split_whitespace().any(|part| word == part))
            });
            let (idx, _) = matches.next()?;
            matches.next().is_none().then_some(idx)
        })?;
        Some(self.resume_index(idx, now))
    }

    /// If `incoming` explicitly references a parked topic label, swaps it into `self.state`
    /// (parking any currently active topic) and returns the resumed topic label.
    pub fn resume_matching_parked(
        &mut self,
        incoming: &ProposalText,
        now: DateTime<Utc>,
    ) -> Option<TopicLabel> {
        let lower = incoming.as_str().to_ascii_lowercase();
        let active = match &self.state {
            SessionState::Clarifying { draft, .. } => Some(draft),
            SessionState::AwaitingConfirmation { proposal, .. } => Some(proposal),
            SessionState::Idle => None,
        };
        if active.is_some_and(|draft| {
            lower.contains(&TopicLabel::from_proposal(draft).as_str().to_lowercase())
        }) {
            return None;
        }
        let mut hits = self.parked_topics.iter().enumerate().filter(|(_, t)| {
            let label = t.label.as_str().to_lowercase();
            label.len() >= 3
                && lower
                    .split(|c: char| !c.is_alphanumeric())
                    .collect::<Vec<_>>()
                    .windows(label.split_whitespace().count())
                    .any(|words| words.join(" ") == label)
        });
        let (idx, _) = hits.next()?;
        if hits.next().is_some() {
            return None;
        }
        Some(self.resume_index(idx, now))
    }

    fn resume_index(&mut self, idx: usize, now: DateTime<Utc>) -> TopicLabel {
        let resumed = self.parked_topics.remove(idx);
        let _ = self.park_active(now);
        self.active_thread_id = resumed.thread_id;
        self.state = resumed.state;
        self.active_original_draft = resumed.original_draft;
        self.active_revisions = resumed.revisions;
        self.updated_at = now;
        resumed.label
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
        #[serde(default)]
        offer: Option<crate::DraftOffer>,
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
    /// Two-factor authentication OTP submission (e.g. `"VERIFY 123456"`, `"OTP 123456"`, or `"123456"`).
    VerifyOtp {
        code: OtpCode,
    },
    /// Side-effect-free open-world information query (e.g. `"Find information about IKEA"`, `"What is the capital of Botswana?"`).
    AskWorld(SearchQuery),
    /// On-demand personal + organisational morning brief (`"BRIEF"`, `"MORNING BRIEF"`).
    MorningBrief,
    /// Confirms an open commitment is still on track (`"ON TRACK C-A1B2"`).
    ConfirmOnTrack {
        id: CommitmentId,
    },
    /// Proactively requests more time or adjusts an open commitment (`"EXTEND C-A1B2 Monday vendor delayed"`).
    RequestMoreTime {
        id: CommitmentId,
        update: ProposalText,
    },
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
            "BRIEF" | "MORNING BRIEF" | "DAILY BRIEF" | "TODAYS BRIEF" | "TODAY'S BRIEF" => {
                return Self::MorningBrief;
            }
            "HELP" | "?" => return Self::Help,
            "STOP" | "UNSUBSCRIBE" => return Self::OptOut,
            "START" | "RESUME" => return Self::OptIn,
            "ADJUST" | "1" => return Self::ApplyAdjustment(AdjustmentChoice::FIRST),
            _ => {}
        }

        if let Some(check_in_cmd) = parse_checkin_or_renegotiate_command(trimmed) {
            return check_in_cmd;
        }

        if looks_like_status_question(trimmed) {
            return Self::Status;
        }

        if let Some(code) = parse_otp_command(trimmed) {
            return Self::VerifyOtp { code };
        }

        if let Some(query) = parse_world_query(trimmed) {
            return Self::AskWorld(query);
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

/// Parses a 2FA OTP submission (`"VERIFY 123456"`, `"OTP 123456"`, `"CODE 123456"`, or bare `"123456"`).
fn parse_otp_command(raw: &str) -> Option<OtpCode> {
    let trimmed = raw.trim();
    if let Ok(code) = OtpCode::parse(trimmed) {
        return Some(code);
    }
    let mut parts = trimmed.split_whitespace();
    let verb = parts.next()?.to_ascii_uppercase();
    let code_tok = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    match verb.as_str() {
        "VERIFY" | "OTP" | "CODE" | "2FA" => OtpCode::parse(code_tok).ok(),
        _ => None,
    }
}

/// Parses check-in responses (`"ON TRACK C-A1B2"`) and post-commit renegotiation commands
/// (`"EXTEND C-A1B2 Monday vendor slipped"`, `"RESCHEDULE C-A1B2 Dec 5"`, `"MORE TIME C-A1B2 Friday"`).
fn parse_checkin_or_renegotiate_command(raw: &str) -> Option<Command> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();

    for on_track_prefix in ["on track ", "ontrack ", "still on track ", "still on "] {
        if let Some(rest) = lower.strip_prefix(on_track_prefix) {
            let tok = rest.trim();
            if !tok.contains(char::is_whitespace)
                && looks_like_sms_commitment_id(tok)
                && let Ok(id) = CommitmentId::parse(tok)
            {
                return Some(Command::ConfirmOnTrack { id });
            }
        }
    }

    for multi_prefix in ["need more time ", "more time "] {
        if let Some(_rest) = lower.strip_prefix(multi_prefix) {
            let orig_rest = trimmed.get(multi_prefix.len()..)?.trim();
            let mut parts = orig_rest.splitn(2, char::is_whitespace);
            let id_tok = parts.next()?;
            let update_raw = parts.next()?.trim();
            if looks_like_sms_commitment_id(id_tok)
                && let Ok(id) = CommitmentId::parse(id_tok)
                && let Ok(update) = ProposalText::parse(update_raw)
            {
                return Some(Command::RequestMoreTime { id, update });
            }
        }
    }

    let mut parts = trimmed.splitn(3, char::is_whitespace);
    let verb = parts.next()?.to_ascii_uppercase();
    let id_tok = parts.next()?;
    let update_raw = parts.next()?.trim();
    if matches!(verb.as_str(), "EXTEND" | "RESCHEDULE" | "POSTPONE")
        && looks_like_sms_commitment_id(id_tok)
        && let Ok(id) = CommitmentId::parse(id_tok)
        && let Ok(update) = ProposalText::parse(update_raw)
    {
        return Some(Command::RequestMoreTime { id, update });
    }
    None
}

/// Recognizes open-world lookup commands and factual questions so the SMS flow can answer
/// via Tavily / Gemini / local Qwen without mutating or corrupting active commitment drafts.
fn parse_world_query(raw: &str) -> Option<SearchQuery> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();

    let explicit_prefixes = [
        "find information about ",
        "find information on ",
        "find info about ",
        "find info on ",
        "find out about ",
        "search for ",
        "search ",
        "look up ",
        "lookup ",
        "tell me about ",
        "ask: ",
        "web: ",
        "info: ",
    ];
    if let Some(prefix) = explicit_prefixes.iter().find(|p| lower.starts_with(**p)) {
        let rest = trimmed.get(prefix.len()..)?.trim();
        if !rest.is_empty() {
            return SearchQuery::parse(trimmed).ok();
        }
    }

    let clean = lower.trim_end_matches(['?', '!', '.']).trim();
    if clean.split_whitespace().count() > 24 {
        return None;
    }

    let commitment_cues = [
        "deliver",
        "send ",
        "ship ",
        "submit ",
        "finish ",
        "complete ",
        "quote",
        "contract",
        "proposal",
        "deadline",
        "due ",
        "by monday",
        "by tuesday",
        "by wednesday",
        "by thursday",
        "by friday",
        "responsible",
        "taking this",
        "promise",
        "commit",
        "audit",
        "c-",
        "org-",
    ];
    if commitment_cues.iter().any(|cue| clean.contains(cue)) {
        return None;
    }

    let factual_starts = [
        "what is ",
        "what's ",
        "whats ",
        "what are ",
        "what was ",
        "who is ",
        "who's ",
        "who are ",
        "who was ",
        "where is ",
        "where's ",
        "where are ",
        "when is ",
        "when was ",
        "how many ",
        "how much is ",
        "how far ",
        "how old ",
        "how tall ",
        "why is ",
        "why do ",
        "capital of ",
        "population of ",
        "currency of ",
        "weather in ",
    ];
    if factual_starts.iter().any(|p| clean.starts_with(p)) {
        return SearchQuery::parse(trimmed).ok();
    }

    None
}
