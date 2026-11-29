use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{PrimitiveError, SmsBody};

/// Maximum number of risk drivers allowed by the locked 3-field schema (`model/training/scope.md`).
pub const MAX_PRIMARY_RISKS: usize = 3;

#[derive(Debug, Error)]
pub enum ForecastError {
    #[error("model response was not valid JSON: {0}")]
    InvalidJson(#[from] serde_json::Error),
    #[error("primitive validation failed: {0}")]
    InvalidPrimitive(#[from] PrimitiveError),
    #[error("schema violation: {0}")]
    SchemaViolation(String),
}

/// A single concise, grounded risk driver.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RiskDriver(String);

impl RiskDriver {
    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(PrimitiveError::Empty {
                field: "risk_driver",
            });
        }
        Ok(Self(trimmed.to_string()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for RiskDriver {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<RiskDriver> for String {
    fn from(value: RiskDriver) -> Self {
        value.0
    }
}

impl fmt::Display for RiskDriver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Bounded list of `0..=3` risk drivers — makes >3 risks unrepresentable at the type level.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<RiskDriver>", into = "Vec<RiskDriver>")]
pub struct RiskList(Vec<RiskDriver>);

impl RiskList {
    pub fn new(items: Vec<RiskDriver>) -> Result<Self, ForecastError> {
        if items.len() > MAX_PRIMARY_RISKS {
            return Err(ForecastError::SchemaViolation(format!(
                "primary_risks has {} items (max {MAX_PRIMARY_RISKS})",
                items.len()
            )));
        }
        Ok(Self(items))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[RiskDriver] {
        &self.0
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl TryFrom<Vec<RiskDriver>> for RiskList {
    type Error = ForecastError;

    fn try_from(value: Vec<RiskDriver>) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<RiskList> for Vec<RiskDriver> {
    fn from(value: RiskList) -> Self {
        value.0
    }
}

/// A single concrete, constraint-respecting adjustment recommendation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Adjustment(String);

impl Adjustment {
    pub fn parse(raw: &str) -> Result<Self, PrimitiveError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(PrimitiveError::Empty {
                field: "adjustment",
            });
        }
        Ok(Self(trimmed.to_string()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Adjustment {
    type Error = PrimitiveError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<Adjustment> for String {
    fn from(value: Adjustment) -> Self {
        value.0
    }
}

impl fmt::Display for Adjustment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Forecasted likelihood of delivering the original scope by the original deadline at agreed quality.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Likelihood {
    High,
    Medium,
    Low,
    OutOfScope,
}

impl Likelihood {
    #[must_use]
    pub const fn sms_badge(self) -> &'static str {
        match self {
            Self::High => "HIGH",
            Self::Medium => "MEDIUM",
            Self::Low => "LOW",
            Self::OutOfScope => "NEEDS CLARIFICATION",
        }
    }
}

impl fmt::Display for Likelihood {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
            Self::OutOfScope => "out_of_scope",
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawForecast {
    success_likelihood: Likelihood,
    primary_risks: RiskList,
    recommended_adjustments: Vec<Adjustment>,
}

/// Exact 3-field forecast schema locked in `model/training/scope.md`.
///
/// Planning judgment (`approve` / `adjust_first` / `decline`) is intentionally excluded
/// from the model output; callers decide whether to accept a risky promise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawForecast")]
pub struct Forecast {
    success_likelihood: Likelihood,
    primary_risks: RiskList,
    recommended_adjustments: Vec<Adjustment>,
}

impl Forecast {
    /// Constructs a validated `Forecast`, enforcing `OutOfScope` completeness invariants.
    pub fn new(
        success_likelihood: Likelihood,
        primary_risks: RiskList,
        recommended_adjustments: Vec<Adjustment>,
    ) -> Result<Self, ForecastError> {
        if success_likelihood == Likelihood::OutOfScope {
            if primary_risks.is_empty() {
                return Err(ForecastError::SchemaViolation(
                    "out_of_scope forecast must cite missing details in primary_risks".to_string(),
                ));
            }
            if recommended_adjustments.is_empty() {
                return Err(ForecastError::SchemaViolation(
                    "out_of_scope forecast must request missing details in recommended_adjustments"
                        .to_string(),
                ));
            }
        }

        Ok(Self {
            success_likelihood,
            primary_risks,
            recommended_adjustments,
        })
    }

    #[must_use]
    pub const fn success_likelihood(&self) -> Likelihood {
        self.success_likelihood
    }

    #[must_use]
    pub fn primary_risks(&self) -> &[RiskDriver] {
        self.primary_risks.as_slice()
    }

    #[must_use]
    pub fn recommended_adjustments(&self) -> &[Adjustment] {
        &self.recommended_adjustments
    }

    /// Parses raw model output (stripping accidental markdown fences) and enforces the locked schema.
    pub fn parse_and_validate(raw: &str) -> Result<Self, ForecastError> {
        let cleaned = strip_code_fences(raw);
        let forecast: Self = serde_json::from_str(cleaned)?;
        Ok(forecast)
    }

    /// Enforces immovable-deadline discipline on `Medium` and `Low` forecasts: when `proposal`
    /// carries a rigid cutoff cue (e.g. `fixed`, `immovable`, `regulatory`, `portal closes`),
    /// strips any adjustment that recommends moving, extending, or renegotiating the deadline,
    /// substituting a scope/capacity fallback if no other adjustment remains.
    #[must_use]
    pub fn enforce_fixed_deadline_constraints(mut self, proposal: &crate::ProposalText) -> Self {
        if !matches!(
            self.success_likelihood,
            Likelihood::Medium | Likelihood::Low
        ) || !proposal_has_rigid_deadline(proposal.as_str())
        {
            return self;
        }

        let had_adjustments = !self.recommended_adjustments.is_empty();
        self.recommended_adjustments
            .retain(|adj| !adjustment_moves_fixed_deadline(adj.as_str()));

        if had_adjustments
            && self.recommended_adjustments.is_empty()
            && let Ok(fallback) = Adjustment::parse(
                "Keep the fixed deadline and trim non-essential scope or dedicate focused capacity",
            )
        {
            self.recommended_adjustments.push(fallback);
        }
        self
    }

    /// Formats a natural, single-question clarification reply with zero internal jargon.
    #[must_use]
    pub fn format_clarification_sms(&self, round: crate::ClarificationRound) -> SmsBody {
        let raw_question = self.recommended_adjustments.first().map_or(
            "Who's taking this on, what's the result, and when is it due?",
            Adjustment::as_str,
        );
        let question = crate::dialog::humanize_clarification_text(raw_question, None);

        let text = if round.get() == 1 {
            question
        } else {
            format!("{question} (Or reply NO to start over.)")
        };

        let bounded: String = text
            .chars()
            .take(crate::primitives::MAX_SMS_CHARS)
            .collect();
        SmsBody::parse(&bounded).unwrap_or_else(|_| {
            SmsBody::parse("Who's taking this on, what's the result, and when is it due?")
                .unwrap_or_else(|_| unreachable!())
        })
    }

    /// Short SMS rendering using only the risks and selectable options actually stored.
    #[must_use]
    pub fn format_iteration_sms(&self) -> SmsBody {
        let outlook = match self.success_likelihood {
            Likelihood::High => "Looks good",
            Likelihood::Medium => "Looks doable, with some risk",
            Likelihood::Low => "This looks hard to deliver as promised",
            Likelihood::OutOfScope => return self.format_sms(),
        };
        let mut lines = vec![
            self.primary_risks()
                .first()
                .map_or_else(|| format!("{outlook}."), |r| format!("{outlook}. {r}")),
        ];
        for (i, adj) in self.recommended_adjustments().iter().take(3).enumerate() {
            lines.push(format!("{}) {adj}", i + 1));
        }
        let action = if self.recommended_adjustments().is_empty() {
            "YES to track, or text a change."
        } else {
            "Choose a number, text a change, or YES to track as written."
        };
        lines.push(action.to_owned());
        SmsBody::parse(&lines.join("\n")).unwrap_or_else(|_| self.format_sms())
    }

    /// Formats the forecast as a concise, natural, propose-and-steer SMS reply.
    #[must_use]
    pub fn format_sms(&self) -> SmsBody {
        let mut lines = Vec::new();

        match self.success_likelihood {
            Likelihood::OutOfScope => {
                let question = self.recommended_adjustments.first().map_or(
                    "Who's taking this on, what's the result, and when is it due?",
                    Adjustment::as_str,
                );
                lines.push(question.to_string());
            }
            Likelihood::High => {
                lines.push(
                    "Looks solid — high chance of landing on time. Reply YES to track it, or text any tweak."
                        .to_string(),
                );
            }
            Likelihood::Medium | Likelihood::Low => {
                let risk_summary = self
                    .primary_risks
                    .as_slice()
                    .iter()
                    .map(RiskDriver::as_str)
                    .collect::<Vec<_>>()
                    .join("; ");

                let lead = match self.success_likelihood {
                    Likelihood::Low => {
                        if risk_summary.is_empty() {
                            "Heads up — this looks tough to hit as written.".to_string()
                        } else {
                            format!("Heads up — tough to hit as written: {risk_summary}.")
                        }
                    }
                    Likelihood::Medium => {
                        if risk_summary.is_empty() {
                            "Looks doable, with a bit of risk.".to_string()
                        } else {
                            format!("Looks doable, with some risk: {risk_summary}.")
                        }
                    }
                    Likelihood::High | Likelihood::OutOfScope => unreachable!(),
                };
                lines.push(lead);

                let choices: Vec<&Adjustment> = self
                    .recommended_adjustments
                    .iter()
                    .take(usize::from(crate::primitives::MAX_ADJUSTMENT_CHOICES))
                    .collect();

                if choices.is_empty() {
                    lines.push(
                        "Reply YES to track it as-is, text a tweak, or NO to drop.".to_string(),
                    );
                } else {
                    lines.push("Want to tighten it up?".to_string());
                    for (idx, adj) in choices.iter().enumerate() {
                        lines.push(format!("{}) {adj}", idx + 1));
                    }
                    let range_hint = if choices.len() == 1 {
                        "1".to_string()
                    } else {
                        format!("1-{}", choices.len())
                    };
                    lines.push(format!(
                        "Reply {range_hint} to apply, text a tweak, YES to track it as-is, or NO to drop."
                    ));
                }
            }
        }

        let joined = lines.join("\n");
        let bounded: String = joined
            .chars()
            .take(crate::primitives::MAX_SMS_CHARS)
            .collect();
        SmsBody::parse(&bounded).unwrap_or_else(|_| {
            SmsBody::parse("Ready when you are — reply YES to track it or text a tweak.")
                .unwrap_or_else(|_| unreachable!())
        })
    }
}

impl TryFrom<RawForecast> for Forecast {
    type Error = ForecastError;

    fn try_from(raw: RawForecast) -> Result<Self, Self::Error> {
        Self::new(
            raw.success_likelihood,
            raw.primary_risks,
            raw.recommended_adjustments,
        )
    }
}

fn strip_code_fences(raw: &str) -> &str {
    let trimmed = raw.trim();
    let without_open = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```JSON"))
        .or_else(|| trimmed.strip_prefix("```"))
        .unwrap_or(trimmed);
    without_open
        .strip_suffix("```")
        .unwrap_or(without_open)
        .trim()
}

const RIGID_DEADLINE_CUES: &[&str] = &[
    "immovable",
    "cannot move",
    "can't move",
    "fixed",
    "hard launch",
    "hard cutoff",
    "no extensions",
    "closes",
    "cutoff",
    "regulator",
    "regulatory",
    "statutory",
    "insurer",
    "state portal",
    "city portal",
    "esubmitter",
    "sponsor portal",
    "app store feature slot",
    "already booked",
    "investor day",
    "black friday",
    "lease on the old floor ends",
];

const DEADLINE_MOVE_STEMS: &[&str] = &[
    "extend",
    "extension",
    "renegotiat",
    "reschedul",
    "postpon",
    "delay the",
    "delay filing",
    "delay submission",
    "push back",
    "later date",
    "revised date",
    "revised filing",
    "revised deadline",
    "new deadline",
    "new submission",
    "move the ",
    "reset the ",
    "grace period",
    "late-filing grace",
    "late-filing accommodation",
    "decouple the launch",
    "on or after",
];

const DEADLINE_NOUNS: &[&str] = &[
    "date",
    "deadline",
    "window",
    "cutoff",
    "filing",
    "submission",
    "release",
    "launch",
    "lock",
    "committee",
    "grace",
    "extension",
    "extensions",
    "timeline",
];

/// Returns `true` when `proposal` states a fixed, regulatory, statutory, or immovable cutoff.
#[must_use]
pub fn proposal_has_rigid_deadline(proposal: &str) -> bool {
    let lower = proposal.replace('\u{2019}', "'").to_ascii_lowercase();
    RIGID_DEADLINE_CUES.iter().any(|cue| lower.contains(cue))
}

fn adjustment_moves_fixed_deadline(adj: &str) -> bool {
    let lower = adj.replace('\u{2019}', "'").to_ascii_lowercase();
    DEADLINE_MOVE_STEMS.iter().any(|stem| lower.contains(stem))
        && DEADLINE_NOUNS.iter().any(|noun| lower.contains(noun))
}
