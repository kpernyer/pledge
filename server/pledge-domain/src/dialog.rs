use std::fmt::{self, Write as _};

use chrono::{DateTime, Datelike, Duration, Utc, Weekday};
use serde::{Deserialize, Serialize};

use crate::{
    Adjustment, ClarificationRound, CommitmentRecord, DisplayName, Forecast, Likelihood,
    PrimitiveError, ProposalText, SmsBody,
};

/// Maximum length of a parsed owner name in characters.
pub const MAX_OWNER_NAME_CHARS: usize = 60;
/// Maximum length of a parsed counterparty / receiving party name in characters.
pub const MAX_COUNTERPARTY_CHARS: usize = 80;

/// Validated owner name suggested from prior commitments (e.g. `"Hans"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct OwnerName(String);

impl OwnerName {
    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(PrimitiveError::Empty {
                field: "owner_name",
            });
        }
        let len = trimmed.chars().count();
        if len > MAX_OWNER_NAME_CHARS {
            return Err(PrimitiveError::TooLong {
                field: "owner_name",
                actual: len,
                max: MAX_OWNER_NAME_CHARS,
            });
        }
        Ok(Self(trimmed.to_string()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for OwnerName {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<OwnerName> for String {
    fn from(value: OwnerName) -> Self {
        value.0
    }
}

impl fmt::Display for OwnerName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validated receiving party / counterparty name (e.g. `"Oslo Bank"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CounterpartyName(String);

impl CounterpartyName {
    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(PrimitiveError::Empty {
                field: "counterparty_name",
            });
        }
        let len = trimmed.chars().count();
        if len > MAX_COUNTERPARTY_CHARS {
            return Err(PrimitiveError::TooLong {
                field: "counterparty_name",
                actual: len,
                max: MAX_COUNTERPARTY_CHARS,
            });
        }
        Ok(Self(trimmed.to_string()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for CounterpartyName {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<CounterpartyName> for String {
    fn from(value: CounterpartyName) -> Self {
        value.0
    }
}

impl fmt::Display for CounterpartyName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Elapsed-silence threshold (`90` seconds) separating an immediate back-and-forth exchange
/// from a returning turn where Pledge should explicitly anchor the subject (`"In regards to ..."`).
pub const RECENT_TURN_WINDOW_SECS: i64 = 90;

/// A calendar-aware suggested due date offered to move an SMS dialog forward.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DateSuggestion {
    pub label: String,
    pub iso_date: String,
}

/// Conversational recency of the active SMS thread, governing whether pronouns like `"this"`
/// are clear (`Immediate`) or must be replaced by an explicit topic reference (`Returning`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ThreadRecency {
    /// Previous turn happened `< 90s` ago (or this is Turn 1 of a brand-new topic).
    #[default]
    Immediate,
    /// User returned after `>= 90s` (minutes or hours later) to an existing thread.
    Returning { idle_secs: u64, subject: String },
}

impl ThreadRecency {
    #[must_use]
    pub fn from_previous_turn(
        previous_updated_at: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
        proposal: &ProposalText,
    ) -> Self {
        let Some(prev) = previous_updated_at else {
            return Self::Immediate;
        };
        let elapsed = now.signed_duration_since(prev).num_seconds();
        if elapsed < RECENT_TURN_WINDOW_SECS {
            return Self::Immediate;
        }
        Self::Returning {
            idle_secs: u64::try_from(elapsed).unwrap_or(90),
            subject: DialogContext::concise_subject(proposal),
        }
    }

    /// Scrubs leaked rubric jargon (`"specific deliverable we can observe"`, `"this task"`)
    /// and, when `Returning`, anchors the reply with `"In regards to \"<subject>\" — ..."`.
    #[must_use]
    pub fn anchor_reply(&self, reply: SmsBody, proposal: &ProposalText) -> SmsBody {
        let concrete_subj = DialogContext::concrete_subject_opt(proposal);
        let scrubbed = humanize_clarification_text(reply.as_str(), concrete_subj.as_deref());

        let anchored = match self {
            Self::Immediate => scrubbed,
            Self::Returning { subject, .. } => {
                let lower = scrubbed.to_ascii_lowercase();
                if lower.starts_with("in regards to ")
                    || lower.contains(&subject.to_ascii_lowercase())
                {
                    scrubbed
                } else {
                    anchor_with_subject(&scrubbed, subject)
                }
            }
        };

        let bounded: String = anchored
            .chars()
            .take(crate::primitives::MAX_SMS_CHARS)
            .collect();
        SmsBody::parse(&bounded).unwrap_or(reply)
    }
}

/// Rich conversational context passed to an `SmsComposer` (LLM or deterministic fallback)
/// while keeping the underlying 3-field `Forecast` schema strictly locked.
#[derive(Debug, Clone)]
pub struct DialogContext {
    pub proposal: ProposalText,
    pub forecast: Forecast,
    pub clarification_round: Option<ClarificationRound>,
    pub recent_owners: Vec<OwnerName>,
    pub suggested_dates: Vec<DateSuggestion>,
    pub counterparty: Option<CounterpartyName>,
    pub applied_adjustment: Option<Adjustment>,
    pub recency: ThreadRecency,
}

impl DialogContext {
    /// Computes two calendar-aware date suggestions from `now`:
    /// 1) the next business day (Mon–Fri), and
    /// 2) an upcoming Friday at least 3 days away.
    #[must_use]
    pub fn suggest_dates(now: DateTime<Utc>) -> Vec<DateSuggestion> {
        let first_offset = match now.weekday() {
            Weekday::Fri => 3,
            Weekday::Sat => 2,
            Weekday::Sun | Weekday::Mon | Weekday::Tue | Weekday::Wed | Weekday::Thu => 1,
        };
        let first = now + Duration::days(first_offset);

        let mut second = first + Duration::days(1);
        while second.weekday() != Weekday::Fri || (second - now).num_days() < 3 {
            second += Duration::days(1);
        }

        vec![
            format_date_suggestion(first),
            format_date_suggestion(second),
        ]
    }

    /// Extracts up to `max` distinct previously responsible owners from commitment history.
    #[must_use]
    pub fn extract_recent_owners(records: &[CommitmentRecord], max: usize) -> Vec<OwnerName> {
        let mut out: Vec<OwnerName> = Vec::new();
        for rec in records {
            if out.len() >= max {
                break;
            }
            let candidate = rec
                .responsible
                .clone()
                .or_else(|| extract_owner_from_text(rec.proposal.as_str()));
            if let Some(name) = candidate
                && !out
                    .iter()
                    .any(|existing| existing.as_str().eq_ignore_ascii_case(name.as_str()))
            {
                out.push(name);
            }
        }
        out
    }

    /// Extracts the responsible person for a commitment from:
    /// 1) an explicit mention of a known org teammate's `DisplayName`,
    /// 2) explicit owner phrasing (`"<Name> will ..."`, `"<Name> owns ..."`, `"Owner: <Name>"`), or
    /// 3) first-person phrasing (`"I will ..."`, `"I'll ..."`) mapped to `sender_name`.
    #[must_use]
    pub fn extract_responsible(
        proposal: &ProposalText,
        known_members: &[DisplayName],
        sender_name: Option<&DisplayName>,
    ) -> Option<OwnerName> {
        let raw = proposal.as_str();
        for clause in raw.rsplit(['.', ';', '|', ',', '\n']) {
            let lower = clause.trim().to_lowercase().replace('’', "'");
            if [
                "i will ", "i'll ", "i own ", "i take ", "i commit", "i accept",
            ]
            .iter()
            .any(|s| lower.starts_with(s))
            {
                return sender_name.and_then(|n| OwnerName::parse(n.as_str()).ok());
            }
            for member in known_members {
                let name = member.as_str().to_lowercase();
                let first = name.split_whitespace().next().unwrap_or(&name);
                if [name.as_str(), first].iter().any(|n| {
                    lower.strip_prefix(n).is_some_and(|tail| {
                        [
                            " will ",
                            " owns ",
                            " takes ",
                            " agreed",
                            " confirmed",
                            " accepted",
                        ]
                        .iter()
                        .any(|v| tail.starts_with(v))
                    })
                }) {
                    return OwnerName::parse(member.as_str()).ok();
                }
            }
            if let Some(owner) = extract_owner_from_text(clause) {
                return Some(owner);
            }
        }
        None
    }

    /// Extracts a receiving party (e.g. `"Oslo Bank"` from `"to customer Oslo Bank"`).
    #[must_use]
    pub fn extract_counterparty(proposal: &ProposalText) -> Option<CounterpartyName> {
        let raw = proposal.as_str();
        let lower = raw.to_ascii_lowercase();

        for marker in ["to customer ", "to client ", "for customer ", "to "] {
            if let Some(pos) = lower.find(marker) {
                let start = pos + marker.len();
                let tail = raw.get(start..)?.trim_start();
                let candidate = take_party_phrase(tail);
                if let Some(name) = candidate
                    && let Ok(parsed) = CounterpartyName::parse(&name)
                {
                    return Some(parsed);
                }
            }
        }
        None
    }

    /// Builds a structured prompt for an LLM `SmsComposer` to render a warm, natural SMS reply.
    /// Never passes raw internal labels like `out_of_scope` to the voice model.
    #[must_use]
    pub fn build_composer_prompt(&self) -> String {
        let mut out = String::new();
        out.push_str("What the user has told us so far:\n");
        out.push_str(self.proposal.as_str());
        out.push('\n');
        match &self.recency {
            ThreadRecency::Immediate => {
                out.push_str("Timing: immediate reply (<90s since last message) — stay brief, do not repeat the whole sentence.\n");
            }
            ThreadRecency::Returning { idle_secs, subject } => {
                let mins = (idle_secs / 60).max(1);
                let _ = writeln!(
                    out,
                    "Timing: user returned after ~{mins} min — start with 'In regards to \"{subject}\",' instead of saying 'this' or 'this task'."
                );
            }
        }

        if self.forecast.success_likelihood() == Likelihood::OutOfScope {
            let risk_lower = self
                .forecast
                .primary_risks()
                .iter()
                .map(|r| r.as_str().to_ascii_lowercase())
                .collect::<Vec<_>>()
                .join(" ");
            let missing_owner = risk_lower.contains("owner")
                || risk_lower.contains("who")
                || risk_lower.contains("on the hook");
            let missing_date = risk_lower.contains("date")
                || risk_lower.contains("deadline")
                || risk_lower.contains("when")
                || risk_lower.contains("timing");

            out.push_str("\nStill needed before we can check this:\n");
            for r in self.forecast.primary_risks() {
                let _ = writeln!(out, "- {r}");
            }
            if let Some(party) = &self.counterparty {
                let _ = writeln!(out, "Recipient named in the draft: {party}.");
            }
            if missing_owner {
                if self.recent_owners.is_empty() {
                    out.push_str("Owner options: you, or someone else.\n");
                } else {
                    let names: Vec<&str> =
                        self.recent_owners.iter().map(OwnerName::as_str).collect();
                    let _ = writeln!(
                        out,
                        "Owner options: you, {}, or someone else.",
                        names.join(", ")
                    );
                }
            }
            if missing_date && !self.suggested_dates.is_empty() {
                let dates: Vec<&str> = self
                    .suggested_dates
                    .iter()
                    .map(|d| d.label.as_str())
                    .collect();
                let _ = writeln!(out, "Date options: {}, or another date.", dates.join(", "));
            }
            return out;
        }

        out.push_str("\nForecast (keep this exact outlook and numbered options):\n");
        let _ = writeln!(out, "- outlook: {}", self.forecast.success_likelihood());
        if !self.forecast.primary_risks().is_empty() {
            out.push_str("- risks:\n");
            for r in self.forecast.primary_risks() {
                let _ = writeln!(out, "  * {r}");
            }
        }
        if !self.forecast.recommended_adjustments().is_empty() {
            out.push_str("- options:\n");
            for (idx, adj) in self
                .forecast
                .recommended_adjustments()
                .iter()
                .take(usize::from(crate::primitives::MAX_ADJUSTMENT_CHOICES))
                .enumerate()
            {
                let _ = writeln!(out, "  {}) {adj}", idx + 1);
            }
        }
        if let Some(adj) = &self.applied_adjustment {
            let _ = writeln!(out, "\nJust applied: {adj}");
        }
        out
    }

    /// Deterministic, zero-jargon conversational fallback when no LLM composer is configured
    /// or when the LLM call fails.
    #[must_use]
    pub fn compose_fallback(&self) -> SmsBody {
        let raw = if self.forecast.success_likelihood() == Likelihood::OutOfScope {
            self.compose_clarification_fallback()
        } else {
            let mut parts = Vec::new();
            if let Some(adj) = &self.applied_adjustment {
                parts.push(format!("Updated with: {adj}"));
            }

            parts.push(self.forecast.format_sms().as_str().to_string());

            let joined: String = parts
                .join("\n")
                .chars()
                .take(crate::primitives::MAX_SMS_CHARS)
                .collect();
            SmsBody::parse(&joined).unwrap_or_else(|_| self.forecast.format_sms())
        };
        self.recency.anchor_reply(raw, &self.proposal)
    }

    fn compose_clarification_fallback(&self) -> SmsBody {
        let risk_text = self
            .forecast
            .primary_risks()
            .iter()
            .map(|r| r.as_str().to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        let adj_text = self
            .forecast
            .recommended_adjustments()
            .first()
            .map_or("", Adjustment::as_str)
            .to_ascii_lowercase();
        let combined = format!("{risk_text} {adj_text}");

        let too_vague = risk_text.contains("not enough detail");
        let needs_owner = !too_vague
            && (combined.contains("owner")
                || combined.contains("who")
                || combined.contains("on the hook"));
        let needs_date = !too_vague
            && (combined.contains("date")
                || combined.contains("deadline")
                || combined.contains("when"));

        let owner_prompt = if self.recent_owners.is_empty() {
            "you or someone else".to_string()
        } else {
            let names: Vec<&str> = self
                .recent_owners
                .iter()
                .take(2)
                .map(OwnerName::as_str)
                .collect();
            format!("you, {}, or someone else", names.join(", "))
        };

        let date_prompt = if self.suggested_dates.len() >= 2 {
            format!(
                "{}, {}, or another date",
                self.suggested_dates[0].label, self.suggested_dates[1].label
            )
        } else {
            "when it should be done by".to_string()
        };

        let mut lines = Vec::new();
        let question = match (needs_owner, needs_date) {
            (true, true) => {
                format!("Who's taking this on — {owner_prompt}? And is it due {date_prompt}?")
            }
            (true, false) => format!("Who's taking this on — {owner_prompt}?"),
            (false, true) => format!("When should it be done by — {date_prompt}?"),
            (false, false) => self.forecast.recommended_adjustments().first().map_or_else(
                || "What's the promise, who's taking it on, and when is it due?".to_string(),
                ToString::to_string,
            ),
        };
        lines.push(question);

        if self.clarification_round.is_some_and(|r| r.get() > 1) {
            lines.push("(Reply NO to start over.)".to_string());
        }

        let joined: String = lines
            .join("\n")
            .chars()
            .take(crate::primitives::MAX_SMS_CHARS)
            .collect();
        SmsBody::parse(&joined).unwrap_or_else(|_| {
            self.forecast.format_clarification_sms(
                self.clarification_round
                    .unwrap_or(ClarificationRound::FIRST),
            )
        })
    }
}

fn format_date_suggestion(dt: DateTime<Utc>) -> DateSuggestion {
    DateSuggestion {
        label: dt.format("%A (%b %-d)").to_string(),
        iso_date: dt.format("%Y-%m-%d").to_string(),
    }
}

fn extract_owner_from_text(text: &str) -> Option<OwnerName> {
    let stopwords = [
        "i",
        "we",
        "you",
        "he",
        "she",
        "they",
        "the",
        "a",
        "an",
        "send",
        "please",
        "team",
        "additional",
        "adjustment",
        "detail",
        "it",
        "this",
        "that",
    ];

    // Check patterns like "<Name> owns" or "<Name> will" or "Owner: <Name>"
    for segment in text.split(['|', '.', ';', '\n']) {
        let trimmed = segment.trim();
        let lower = trimmed.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("owner:") {
            let orig_rest = trimmed.get("owner:".len()..)?.trim();
            if let Some(first) = orig_rest.split_whitespace().next() {
                let clean = first.trim_matches(|c: char| !c.is_alphanumeric() && c != '-');
                if !clean.is_empty()
                    && !stopwords.contains(&clean.to_ascii_lowercase().as_str())
                    && !rest.trim().is_empty()
                {
                    return OwnerName::parse(clean).ok();
                }
            }
        }

        let words: Vec<&str> = trimmed.split_whitespace().collect();
        for pair in words.windows(2) {
            let w0 = pair[0].trim_matches(|c: char| !c.is_alphanumeric() && c != '-');
            let w1 = pair[1].to_ascii_lowercase();
            if (w1 == "owns" || w1 == "will")
                && !w0.is_empty()
                && w0.chars().next().is_some_and(char::is_uppercase)
                && !stopwords.contains(&w0.to_ascii_lowercase().as_str())
            {
                return OwnerName::parse(w0).ok();
            }
        }
    }
    None
}

fn take_party_phrase(tail: &str) -> Option<String> {
    let ignore_starts = [
        "send",
        "confirm",
        "be",
        "hit",
        "get",
        "make",
        "do",
        "have",
        "the",
        "a",
        "an",
        "my",
        "our",
        "their",
        "production",
        "staging",
        "friday",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "tomorrow",
        "today",
    ];
    let mut words = Vec::new();
    for raw_word in tail.split_whitespace().take(3) {
        let end_of_clause = raw_word.ends_with(['.', ',', ';', ':', '!', '?']);
        let clean = raw_word.trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '&');
        if clean.is_empty() {
            break;
        }
        let lower = clean.to_ascii_lowercase();
        if words.is_empty() {
            if ignore_starts.contains(&lower.as_str())
                || !clean.chars().next().is_some_and(char::is_uppercase)
            {
                return None;
            }
            words.push(clean);
        } else if clean.chars().next().is_some_and(char::is_uppercase) {
            words.push(clean);
        } else {
            break;
        }
        if end_of_clause {
            break;
        }
    }
    if words.is_empty() {
        None
    } else {
        Some(words.join(" "))
    }
}

impl DialogContext {
    /// Extracts a concise human-readable subject from `proposal` for `"In regards to \"...\""`.
    #[must_use]
    pub fn concise_subject(proposal: &ProposalText) -> String {
        Self::concrete_subject_opt(proposal).unwrap_or_else(|| {
            let raw = proposal.as_str().trim().trim_end_matches(['.', '!', '?']);
            let bounded: String = raw.chars().take(56).collect();
            bounded
        })
    }

    /// Returns `Some(subject)` when `proposal` names an actual work item (as opposed to a bare
    /// pronoun/date fragment like `"By Monday"` or `"Do this by Friday"`).
    #[must_use]
    pub fn concrete_subject_opt(proposal: &ProposalText) -> Option<String> {
        let base = proposal
            .as_str()
            .split(" | Adjustment:")
            .next()
            .unwrap_or(proposal.as_str());
        let first_clause = base
            .split(". ")
            .next()
            .unwrap_or(base)
            .trim()
            .trim_end_matches(['.', '!', '?'])
            .trim();
        let lower = first_clause.to_ascii_lowercase();
        let filler_words = [
            "do",
            "this",
            "it",
            "that",
            "task",
            "work",
            "done",
            "finish",
            "have",
            "get",
            "by",
            "on",
            "before",
            "monday",
            "tuesday",
            "wednesday",
            "thursday",
            "friday",
            "tomorrow",
            "today",
            "next",
            "week",
            "i",
            "will",
            "i'll",
            "me",
            "mine",
        ];
        let has_concrete_noun = lower
            .split(|c: char| !c.is_alphanumeric() && c != '\'')
            .filter(|w| !w.is_empty())
            .any(|w| !filler_words.contains(&w) && w.chars().any(char::is_alphabetic));
        if !has_concrete_noun {
            return None;
        }
        let count = first_clause.chars().count();
        if count <= 60 {
            Some(first_clause.to_string())
        } else {
            let truncated: String = first_clause.chars().take(59).collect();
            Some(format!("{truncated}…"))
        }
    }
}

/// Replaces leaked rubric jargon (`"specific deliverable we can observe"`, `"observable deliverable"`,
/// vague `"this task"`) with plain, precise everyday phrasing.
#[must_use]
pub fn humanize_clarification_text(raw: &str, concrete_subject: Option<&str>) -> String {
    let mut out = raw.to_string();
    for (jargon, plain) in [
        (
            "what specific deliverable we can observe",
            "what concrete result will be ready",
        ),
        (
            "what deliverable we can observe",
            "what concrete result will be ready",
        ),
        (
            "specific deliverable we can observe",
            "concrete result that will be ready",
        ),
        ("observable deliverable", "concrete result"),
        ("specific deliverable", "concrete result"),
        ("deliverable we can observe", "concrete result"),
    ] {
        out = replace_ascii_case_insensitive(&out, jargon, plain);
    }

    if let Some(subj) = concrete_subject {
        out = replace_ascii_case_insensitive(&out, "this task", &format!("\"{subj}\""));
    } else {
        out = replace_ascii_case_insensitive(
            &out,
            "who owns this task",
            "what needs to get done and who's taking it on",
        );
        out = replace_ascii_case_insensitive(&out, "this task", "what needs to get done");
    }
    out
}

fn anchor_with_subject(scrubbed: &str, subject: &str) -> String {
    if let Some(rest) = scrubbed.strip_prefix("Can I put you down to do this ") {
        return format!("In regards to \"{subject}\" — can I put you down {rest}");
    }
    if let Some(rest) = scrubbed.strip_prefix("Are you taking this one on?") {
        return format!("In regards to \"{subject}\" — are you taking it on?{rest}");
    }
    if let Some(rest) = scrubbed.strip_prefix("Who's taking this on") {
        return format!("In regards to \"{subject}\" — who's taking it on{rest}");
    }

    let de_pronouned = replace_ascii_case_insensitive(scrubbed, "do this", "do it");
    let mut chars = de_pronouned.chars();
    let lowered_head = match chars.next() {
        Some(first) if first.is_ascii_uppercase() => {
            let rest = chars.as_str();
            let second_is_upper = rest.chars().next().is_some_and(|c| c.is_ascii_uppercase());
            if second_is_upper || first == 'I' && rest.starts_with([' ', '\'', '’']) {
                de_pronouned
            } else {
                format!("{}{rest}", first.to_ascii_lowercase())
            }
        }
        _ => de_pronouned,
    };
    format!("In regards to \"{subject}\" — {lowered_head}")
}

fn replace_ascii_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }
    let lower_hay = haystack.to_ascii_lowercase();
    let lower_needle = needle.to_ascii_lowercase();
    let mut result = String::with_capacity(haystack.len());
    let mut cursor = 0;
    while let Some(rel) = lower_hay.get(cursor..).and_then(|s| s.find(&lower_needle)) {
        let match_start = cursor + rel;
        let match_end = match_start + needle.len();
        if let Some(before) = haystack.get(cursor..match_start) {
            result.push_str(before);
        }
        result.push_str(replacement);
        cursor = match_end;
    }
    if let Some(tail) = haystack.get(cursor..) {
        result.push_str(tail);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recency_keeps_1s_replies_concise_and_anchors_returning_replies_with_in_regards_to() {
        let now = Utc::now();
        let draft = ProposalText::parse("Send the Oslo Bank contract. By Monday").unwrap();
        let robotic = SmsBody::parse(
            "Could you please confirm who owns this task and what specific deliverable we can observe by Monday?",
        )
        .unwrap();

        // 1 second ago: brief, no "In regards to", jargon & "this task" scrubbed
        let imm = ThreadRecency::from_previous_turn(Some(now - Duration::seconds(1)), now, &draft);
        let fast = imm.anchor_reply(robotic.clone(), &draft);
        assert!(!fast.as_str().starts_with("In regards to"));
        assert!(!fast.as_str().contains("deliverable we can observe"));
        assert!(!fast.as_str().contains("this task"));
        assert!(fast.as_str().contains("\"Send the Oslo Bank contract\""));
        assert!(fast.as_str().contains("concrete result"));

        // 3 hours later: starts with `In regards to "Send the Oslo Bank contract" —`
        let ret = ThreadRecency::from_previous_turn(Some(now - Duration::hours(3)), now, &draft);
        let after_hours = ret.anchor_reply(
            SmsBody::parse(
                "Can I put you down to do this by Mon Nov 30? Say yes or change the date.",
            )
            .unwrap(),
            &draft,
        );
        assert!(
            after_hours
                .as_str()
                .starts_with("In regards to \"Send the Oslo Bank contract\" — can I put you down")
        );
        assert!(!after_hours.as_str().contains("do this"));

        // Bare pronoun-only draft ("Do this by Monday") never says meaningless "who owns this task"
        let bare = ProposalText::parse("Do this by Monday").unwrap();
        let bare_fixed = ThreadRecency::Immediate.anchor_reply(robotic, &bare);
        assert!(!bare_fixed.as_str().contains("this task"));
        assert!(
            bare_fixed
                .as_str()
                .contains("what needs to get done and who's taking it on")
        );
    }
}
