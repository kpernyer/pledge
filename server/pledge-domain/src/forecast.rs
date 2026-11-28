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

    /// Formats a fluid, single-question clarification reply for round `round` of `MAX_CLARIFICATION_ROUNDS`.
    #[must_use]
    pub fn format_clarification_sms(&self, round: crate::ClarificationRound) -> SmsBody {
        let mut lines = vec![format!(
            "Almost there (step {}/{}):",
            round.get(),
            crate::primitives::MAX_CLARIFICATION_ROUNDS
        )];

        if let Some(first_question) = self.recommended_adjustments.first() {
            lines.push(first_question.to_string());
        }

        if let Some(first_risk) = self.primary_risks.as_slice().first() {
            lines.push(format!("Unclear: {first_risk}"));
        }

        lines.push("Just reply with that detail (or NO to start over).".to_string());

        let joined: String = lines
            .join("\n")
            .chars()
            .take(crate::primitives::MAX_SMS_CHARS)
            .collect();
        SmsBody::parse(&joined).unwrap_or_else(|_| {
            SmsBody::parse("Please add owner, deliverable, and deadline.")
                .unwrap_or_else(|_| unreachable!())
        })
    }

    /// Formats the forecast as a concise, propose-and-steer SMS reply.
    #[must_use]
    pub fn format_sms(&self) -> SmsBody {
        let mut lines = Vec::new();
        lines.push(format!(
            "Pledge check: {}",
            self.success_likelihood.sms_badge()
        ));

        if !self.primary_risks.is_empty() {
            lines.push("Risks:".to_string());
            for risk in self.primary_risks.as_slice() {
                lines.push(format!("- {risk}"));
            }
        }

        match self.success_likelihood {
            Likelihood::OutOfScope => {
                if let Some(question) = self.recommended_adjustments.first() {
                    lines.push(question.to_string());
                }
                lines.push("Just reply with the missing detail (or NO to drop).".to_string());
            }
            Likelihood::High => {
                lines.push(
                    "Looks solid. Reply YES to lock it in, text any tweak, or NO to drop."
                        .to_string(),
                );
            }
            Likelihood::Medium | Likelihood::Low => {
                let choices: Vec<&Adjustment> = self
                    .recommended_adjustments
                    .iter()
                    .take(usize::from(crate::primitives::MAX_ADJUSTMENT_CHOICES))
                    .collect();

                if choices.is_empty() {
                    lines.push(
                        "Reply YES/KEEP to lock it in as-is, text a tweak, or NO to drop."
                            .to_string(),
                    );
                } else {
                    lines.push("Next step?".to_string());
                    for (idx, adj) in choices.iter().enumerate() {
                        lines.push(format!("{}) {adj}", idx + 1));
                    }
                    let range_hint = if choices.len() == 1 {
                        "1".to_string()
                    } else {
                        format!("1-{}", choices.len())
                    };
                    lines.push(format!(
                        "Reply {range_hint} to apply & re-check, text your own tweak, YES/KEEP to lock in as-is, or NO to drop."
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
            // Guaranteed non-empty because the header line is always present.
            SmsBody::parse("Pledge check ready.").unwrap_or_else(|_| unreachable!())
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
