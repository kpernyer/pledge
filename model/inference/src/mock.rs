use async_trait::async_trait;
use pledge_domain::{Adjustment, Forecast, Likelihood, ModelPrompt, RiskDriver, RiskList};

use crate::{InferenceError, ModelClient};

/// Deterministic offline mock client that enforces `model/scope.md` rules.
/// Useful for unit tests, CI, and zero-GPU hackathon dry runs.
#[derive(Debug, Default, Clone)]
pub struct HeuristicMockClient;

#[async_trait]
impl ModelClient for HeuristicMockClient {
    fn backend_name(&self) -> String {
        "heuristic-mock".to_string()
    }

    async fn forecast(&self, prompt: &ModelPrompt) -> Result<Forecast, InferenceError> {
        let lower = prompt.as_str().to_ascii_lowercase();
        let proposal = lower
            .split("past commitment outcomes")
            .next()
            .unwrap_or(&lower);

        if is_out_of_scope(proposal) {
            return out_of_scope_forecast();
        }

        evaluate_in_scope(proposal, &lower)
    }
}

fn is_out_of_scope(proposal: &str) -> bool {
    let has_deadline = [
        "by ",
        "friday",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "tomorrow",
        "today",
        "eod",
        "202",
        "nov",
        "dec",
        "jan",
        "week",
    ]
    .iter()
    .any(|k| proposal.contains(k));

    proposal.split_whitespace().count() < 6 || !has_deadline
}

fn out_of_scope_forecast() -> Result<Forecast, InferenceError> {
    let risks = RiskList::new(vec![
        RiskDriver::parse("Missing identifiable owner, deliverable, or target deadline")
            .map_err(pledge_domain::ForecastError::from)?,
    ])?;
    let adjustments = vec![
        Adjustment::parse(
            "Specify who owns the deliverable, what counts as done, and the due date",
        )
        .map_err(pledge_domain::ForecastError::from)?,
    ];
    Ok(Forecast::new(Likelihood::OutOfScope, risks, adjustments)?)
}

fn evaluate_in_scope(proposal: &str, full_lower: &str) -> Result<Forecast, InferenceError> {
    let fixed_deadline = proposal.contains("fixed")
        || proposal.contains("regulatory")
        || proposal.contains("immovable");
    let vendor_dep = proposal.contains("vendor") || proposal.contains("external");
    let shared_staff = proposal.contains("shared") || proposal.contains("50%");
    let zero_history = full_lower.contains("zero prior history");
    let past_slips = full_lower.contains("delivered late")
        || full_lower.contains("missed")
        || full_lower.contains("quality rework");

    let mut risks = Vec::new();
    let mut adjustments = Vec::new();

    if past_slips {
        push_risk(
            &mut risks,
            "Recent history includes late delivery, rework, or missed promises",
        )?;
    }
    if vendor_dep {
        push_risk(
            &mut risks,
            "Critical path depends on an external vendor or another team",
        )?;
        push_adj(
            &mut adjustments,
            "Confirm external vendor handoff date before committing",
        )?;
    }
    if shared_staff {
        push_risk(&mut risks, "Staff are split across concurrent commitments")?;
        push_adj(
            &mut adjustments,
            "Dedicate focused capacity or trim non-essential scope",
        )?;
    }
    if zero_history && risks.len() < 3 {
        push_risk(
            &mut risks,
            "Zero prior commitment history increases delivery uncertainty",
        )?;
    }

    let likelihood =
        if (past_slips && (vendor_dep || fixed_deadline || shared_staff)) || risks.len() >= 3 {
            let adj = if fixed_deadline {
                "Keep the fixed deadline; reduce scope or add dedicated resources"
            } else {
                "Add a 20-30% schedule buffer before confirming"
            };
            push_adj(&mut adjustments, adj)?;
            Likelihood::Low
        } else if !risks.is_empty() {
            if adjustments.is_empty() {
                let adj = if fixed_deadline {
                    "Keep the fixed deadline and agree on a smaller v1 scope"
                } else {
                    "Add a short buffer or confirm prerequisites first"
                };
                push_adj(&mut adjustments, adj)?;
            }
            Likelihood::Medium
        } else {
            Likelihood::High
        };

    risks.truncate(3);
    Ok(Forecast::new(
        likelihood,
        RiskList::new(risks)?,
        adjustments,
    )?)
}

fn push_risk(risks: &mut Vec<RiskDriver>, text: &str) -> Result<(), InferenceError> {
    risks.push(RiskDriver::parse(text).map_err(pledge_domain::ForecastError::from)?);
    Ok(())
}

fn push_adj(adjs: &mut Vec<Adjustment>, text: &str) -> Result<(), InferenceError> {
    adjs.push(Adjustment::parse(text).map_err(pledge_domain::ForecastError::from)?);
    Ok(())
}
