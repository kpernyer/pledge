//! Strongly-typed domain records for sequence-preserving commitment learning,
//! structured suggestion feedback, multi-threaded drafts, morning briefs, and check-ins.

use std::fmt;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    Adjustment, AdjustmentChoice, CommitmentId, CommitmentWindow, DisplayName, Forecast,
    LearningTrace, Likelihood, ModelName, OrgId, OutcomeNote, OwnerName, PhoneNumber,
    PrimitiveError, ProposalText, SmsBody, UserId,
};

macro_rules! define_prefixed_id {
    ($name:ident, $prefix:literal, $short_len:expr, $field_name:literal) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            #[must_use]
            pub fn generate() -> Self {
                let raw = Uuid::new_v4().simple().to_string();
                let short = raw[..$short_len].to_ascii_uppercase();
                Self(format!("{}{short}", $prefix))
            }

            pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
                let trimmed = raw.trim().to_ascii_uppercase();
                let suffix = trimmed.strip_prefix($prefix).unwrap_or(&trimmed);
                if suffix.is_empty()
                    || suffix.len() > 24
                    || !suffix.chars().all(|c| c.is_ascii_alphanumeric())
                {
                    return Err(PrimitiveError::Empty { field: $field_name });
                }
                Ok(Self(format!("{}{suffix}", $prefix)))
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = PrimitiveError;

            fn try_from(value: String) -> Result<Self, Self::Error> {
                Self::parse(&value)
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

define_prefixed_id!(ThreadId, "THR-", 6, "thread_id");
define_prefixed_id!(RevisionId, "REV-", 6, "revision_id");
define_prefixed_id!(FeedbackId, "FBK-", 6, "feedback_id");
define_prefixed_id!(CheckInId, "CHK-", 6, "check_in_id");

/// Bounded monotonic step index (`0..=100`) ordering drafts and renegotiations in a trajectory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u16", into = "u16")]
pub struct RevisionIndex(u16);

impl RevisionIndex {
    pub const FIRST: Self = Self(0);
    pub const MAX_VALUE: u16 = 100;

    pub fn new(index: u16) -> Result<Self, PrimitiveError> {
        if index > Self::MAX_VALUE {
            return Err(PrimitiveError::TooLong {
                field: "revision_index",
                actual: usize::from(index),
                max: usize::from(Self::MAX_VALUE),
            });
        }
        Ok(Self(index))
    }

    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }

    #[must_use]
    pub const fn saturating_next(self) -> Self {
        if self.0 < Self::MAX_VALUE {
            Self(self.0 + 1)
        } else {
            self
        }
    }
}

impl TryFrom<u16> for RevisionIndex {
    type Error = PrimitiveError;

    fn try_from(value: u16) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<RevisionIndex> for u16 {
    fn from(value: RevisionIndex) -> Self {
        value.0
    }
}

/// Bounded lookahead window in calendar days (`1..=14`) for upcoming commitment reminders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct LookaheadHorizon(u8);

impl LookaheadHorizon {
    pub const MIN_DAYS: u8 = 1;
    pub const MAX_DAYS: u8 = 14;
    pub const TOMORROW: Self = Self(1);
    pub const TWO_DAYS: Self = Self(2);
    pub const ONE_WEEK: Self = Self(7);

    pub fn from_days(days: u8) -> Result<Self, PrimitiveError> {
        if !(Self::MIN_DAYS..=Self::MAX_DAYS).contains(&days) {
            return Err(PrimitiveError::TooLong {
                field: "lookahead_horizon_days",
                actual: usize::from(days),
                max: usize::from(Self::MAX_DAYS),
            });
        }
        Ok(Self(days))
    }

    #[must_use]
    pub const fn days(self) -> u8 {
        self.0
    }
}

impl TryFrom<u8> for LookaheadHorizon {
    type Error = PrimitiveError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::from_days(value)
    }
}

impl From<LookaheadHorizon> for u8 {
    fn from(value: LookaheadHorizon) -> Self {
        value.0
    }
}

/// Lifecycle stage of a single step in a commitment's draft-to-outcome trajectory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevisionStage {
    /// Candidate draft scored during clarification or pre-commit adjustment steering.
    DraftEvaluated,
    /// Exact promise locked by the user via `YES` / `KEEP`.
    AcceptedPromise,
    /// Post-commit schedule or scope adjustment recorded via `EXTEND` / `RESCHEDULE`.
    RenegotiatedAfterCommit,
}

impl RevisionStage {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DraftEvaluated => "draft_evaluated",
            Self::AcceptedPromise => "accepted_promise",
            Self::RenegotiatedAfterCommit => "renegotiated_after_commit",
        }
    }
}

/// Statistical observability of a revision's real-world delivery outcome.
///
/// Prevents selective-label / interventional confounding (e.g., if Friday is flagged risky,
/// revised to Monday, and delivered on Monday, Friday is `SupersededBeforeCommit` rather than
/// falsely labeled a successful Friday delivery).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeCensoring {
    /// User steered to a newer draft before locking; delivery under this draft is counterfactually unknown.
    SupersededBeforeCommit,
    /// Thread was cancelled (`NO`) without locking any commitment.
    AbandonedDraft,
    /// Active committed version whose real-world delivery outcome is observable.
    Observable,
    /// Post-commit promise was renegotiated before completion; original deadline was not met as written.
    SupersededByRenegotiation,
}

impl OutcomeCensoring {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SupersededBeforeCommit => "superseded_before_commit",
            Self::AbandonedDraft => "abandoned_draft",
            Self::Observable => "observable",
            Self::SupersededByRenegotiation => "superseded_by_renegotiation",
        }
    }
}

/// Lightweight evaluated draft snapshot held on an active or parked `Session` thread prior to lock/cancel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftRevision {
    pub revision_index: RevisionIndex,
    pub proposal: ProposalText,
    pub due_date: Option<NaiveDate>,
    pub has_fixed_deadline: bool,
    pub forecast: Forecast,
    pub model_version: ModelName,
    pub evaluated_at: DateTime<Utc>,
}

/// Persisted trajectory step stored in `commitment_revisions` (Job 2 sequence learning).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitmentRevision {
    pub id: RevisionId,
    pub thread_id: ThreadId,
    pub commitment_id: Option<CommitmentId>,
    pub org_id: Option<OrgId>,
    pub actor_phone: PhoneNumber,
    pub revision_index: RevisionIndex,
    pub stage: RevisionStage,
    pub proposal: ProposalText,
    pub window: Option<CommitmentWindow>,
    pub due_date: Option<NaiveDate>,
    pub has_fixed_deadline: bool,
    pub forecast: Forecast,
    pub model_version: ModelName,
    pub censoring: OutcomeCensoring,
    pub note: Option<OutcomeNote>,
    pub created_at: DateTime<Utc>,
}

/// Kind of proactive outreach check-in sent by Pledge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckInKind {
    MorningBrief,
    UpcomingReminder,
    OverdueNudge,
}

impl CheckInKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MorningBrief => "morning_brief",
            Self::UpcomingReminder => "upcoming_reminder",
            Self::OverdueNudge => "overdue_nudge",
        }
    }
}

/// Resolution of an outbound check-in (`Unanswered` remains strictly unknown).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckInStatus {
    Unanswered,
    ConfirmedOnTrack,
    RequestedMoreTime,
    OutcomeRecorded,
}

impl CheckInStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unanswered => "unanswered",
            Self::ConfirmedOnTrack => "confirmed_on_track",
            Self::RequestedMoreTime => "requested_more_time",
            Self::OutcomeRecorded => "outcome_recorded",
        }
    }
}

/// Exact suggestion presented to the user during Job-1 conversation assistance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SuggestionSubject {
    SelfAndDate {
        offered_date: NaiveDate,
    },
    DateOnly {
        offered_date: NaiveDate,
    },
    SelfOwnerOnly,
    RiskAdjustmentMenu {
        prior_likelihood: Likelihood,
        options: Vec<Adjustment>,
    },
    ProactiveCheckIn {
        commitment_id: CommitmentId,
        check_in_kind: CheckInKind,
        effective_due_date: Option<NaiveDate>,
    },
}

impl SuggestionSubject {
    #[must_use]
    pub const fn kind_str(&self) -> &'static str {
        match self {
            Self::SelfAndDate { .. } => "self_and_date_offer",
            Self::DateOnly { .. } => "date_offer",
            Self::SelfOwnerOnly => "self_owner_offer",
            Self::RiskAdjustmentMenu { .. } => "risk_adjustment_menu",
            Self::ProactiveCheckIn { .. } => "proactive_check_in",
        }
    }

    #[must_use]
    pub const fn offered_date(&self) -> Option<NaiveDate> {
        match self {
            Self::SelfAndDate { offered_date } | Self::DateOnly { offered_date } => {
                Some(*offered_date)
            }
            Self::ProactiveCheckIn {
                effective_due_date, ..
            } => *effective_due_date,
            Self::SelfOwnerOnly | Self::RiskAdjustmentMenu { .. } => None,
        }
    }
}

/// Unambiguous user action taken in response to a `SuggestionSubject` (Job-1 ground truth).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum SuggestionResolution {
    AcceptedAsOffered,
    SelectedAdjustmentOption {
        choice: AdjustmentChoice,
        adjustment: Adjustment,
    },
    DateOverridden {
        phrase: ProposalText,
        resolved_due_date: Option<NaiveDate>,
    },
    OwnerDelegated {
        delegated_to: Option<OwnerName>,
    },
    FreeformRefinement {
        text: ProposalText,
    },
    KeptAsWrittenDespiteRisk {
        likelihood: Likelihood,
    },
    DismissedOrCancelled,
}

impl SuggestionResolution {
    #[must_use]
    pub const fn kind_str(&self) -> &'static str {
        match self {
            Self::AcceptedAsOffered => "accepted_as_offered",
            Self::SelectedAdjustmentOption { .. } => "selected_adjustment_option",
            Self::DateOverridden { .. } => "date_overridden",
            Self::OwnerDelegated { .. } => "owner_delegated",
            Self::FreeformRefinement { .. } => "freeform_refinement",
            Self::KeptAsWrittenDespiteRisk { .. } => "kept_as_written_despite_risk",
            Self::DismissedOrCancelled => "dismissed_or_cancelled",
        }
    }

    #[must_use]
    pub const fn resolved_date(&self) -> Option<NaiveDate> {
        match self {
            Self::DateOverridden {
                resolved_due_date, ..
            } => *resolved_due_date,
            _ => None,
        }
    }
}

/// Persisted Job-1 feedback row stored in `suggestion_feedback`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionFeedbackRecord {
    pub id: FeedbackId,
    pub org_id: Option<OrgId>,
    pub user_id: Option<UserId>,
    pub phone: PhoneNumber,
    pub thread_id: ThreadId,
    pub commitment_id: Option<CommitmentId>,
    pub original_draft: ProposalText,
    pub subject: SuggestionSubject,
    pub resolution: SuggestionResolution,
    pub recorded_at: DateTime<Utc>,
}

/// Persisted proactive outreach row stored in `outreach_check_ins`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutreachCheckIn {
    pub id: CheckInId,
    pub org_id: Option<OrgId>,
    pub user_id: Option<UserId>,
    pub recipient_phone: PhoneNumber,
    pub commitment_id: Option<CommitmentId>,
    pub kind: CheckInKind,
    pub local_date: NaiveDate,
    pub sent_body: SmsBody,
    pub status: CheckInStatus,
    pub sent_at: DateTime<Utc>,
    pub responded_at: Option<DateTime<Utc>>,
}

/// Receipt for a single user's personalised morning brief delivery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserMorningBriefReceipt {
    pub user_id: UserId,
    pub display_name: DisplayName,
    pub phone: PhoneNumber,
    pub personal_open_count: usize,
    pub personal_due_soon_count: usize,
    pub parked_draft_count: usize,
    pub org_due_today_count: usize,
    pub body: SmsBody,
}

/// Summary returned when dispatching an organisation-wide morning brief (`POST /api/v1/orgs/{id}/morning-brief`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MorningBriefBatchReceipt {
    pub org_id: OrgId,
    pub local_date: NaiveDate,
    pub sent: Vec<UserMorningBriefReceipt>,
    pub skipped_opted_out_or_unverified: usize,
    pub skipped_already_sent_today: usize,
}

/// Summary returned when dispatching upcoming/overdue commitment check-ins (`POST /api/v1/orgs/{id}/reminders`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderBatchReceipt {
    pub org_id: OrgId,
    pub local_date: NaiveDate,
    pub horizon_days: u8,
    pub sent_check_ins: Vec<OutreachCheckIn>,
    pub skipped_already_reminded_today: usize,
    pub skipped_opted_out: usize,
}

/// Combined two-job learning export (`GET /api/v1/learning-dataset`) preserving full sequence order
/// and explicitly separating observed outcomes, censored revisions, suggestion uptake, and unanswered open items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearningDatasetBundle {
    pub commitment_traces: Vec<LearningTrace>,
    pub revisions: Vec<CommitmentRevision>,
    pub suggestion_feedback: Vec<SuggestionFeedbackRecord>,
    pub check_ins: Vec<OutreachCheckIn>,
    pub unanswered_open_commitments: usize,
}
