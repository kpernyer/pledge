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

/// A calendar-aware suggested due date offered to move an SMS dialog forward.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DateSuggestion {
    pub label: String,
    pub iso_date: String,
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
        let tokens: Vec<String> = raw
            .split_whitespace()
            .map(|w| {
                w.trim_matches(|c: char| !c.is_alphanumeric() && c != '-')
                    .to_ascii_lowercase()
            })
            .filter(|w| !w.is_empty())
            .collect();

        for member in known_members {
            let first_word = member
                .as_str()
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if !first_word.is_empty()
                && tokens.iter().any(|t| t == &first_word)
                && let Ok(owner) = OwnerName::parse(member.as_str())
            {
                return Some(owner);
            }
        }

        if let Some(owner) = extract_owner_from_text(raw) {
            return Some(owner);
        }

        if let Some(sender) = sender_name
            && tokens
                .iter()
                .any(|t| matches!(t.as_str(), "i" | "ill" | "im" | "me" | "myself"))
        {
            return OwnerName::parse(sender.as_str()).ok();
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
                let _ = writeln!(
                    out,
                    "Default assumption: done once {party} confirms OK (mention briefly if turn 1)."
                );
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
        if let Some(party) = &self.counterparty
            && !self
                .proposal
                .as_str()
                .to_ascii_lowercase()
                .contains("confirm")
        {
            let _ = writeln!(out, "Default assumption: done once {party} confirms OK.");
        }

        out
    }

    /// Deterministic, zero-jargon conversational fallback when no LLM composer is configured
    /// or when the LLM call fails.
    #[must_use]
    pub fn compose_fallback(&self) -> SmsBody {
        if self.forecast.success_likelihood() == Likelihood::OutOfScope {
            return self.compose_clarification_fallback();
        }

        let mut parts = Vec::new();
        if let Some(adj) = &self.applied_adjustment {
            parts.push(format!("Updated with: {adj}"));
        }

        if let Some(party) = &self.counterparty
            && !self
                .proposal
                .as_str()
                .to_ascii_lowercase()
                .contains("confirm")
        {
            parts.push(format!("(Assuming done once {party} confirms OK.)"));
        }

        parts.push(self.forecast.format_sms().as_str().to_string());

        let joined: String = parts
            .join("\n")
            .chars()
            .take(crate::primitives::MAX_SMS_CHARS)
            .collect();
        SmsBody::parse(&joined).unwrap_or_else(|_| self.forecast.format_sms())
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
        if let Some(party) = &self.counterparty
            && self.clarification_round.map(ClarificationRound::get) == Some(1)
        {
            lines.push(format!(
                "Got it (I'll assume it's done once {party} confirms OK)."
            ));
        }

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
    }
    if words.is_empty() {
        None
    } else {
        Some(words.join(" "))
    }
}
