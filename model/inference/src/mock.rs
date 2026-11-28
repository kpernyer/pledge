use async_trait::async_trait;
use pledge_domain::{
    Adjustment, DialogContext, Forecast, Likelihood, ModelPrompt, RiskDriver, RiskList, SmsBody,
};

use crate::{InferenceError, ModelClient, SmsComposer};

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

        if let Some(oos) = check_missing_details(proposal) {
            return oos;
        }

        evaluate_in_scope(proposal, &lower)
    }
}

#[async_trait]
impl SmsComposer for HeuristicMockClient {
    async fn compose_reply(&self, ctx: &DialogContext) -> SmsBody {
        ctx.compose_fallback()
    }
}

fn check_missing_details(proposal: &str) -> Option<Result<Forecast, InferenceError>> {
    // Strip the prompt wrapper header line so word counts reflect the user's actual message.
    let body = proposal
        .split_once('\n')
        .map_or(proposal, |(_, rest)| rest)
        .trim();

    let has_deadline = [
        "by ",
        "friday",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "saturday",
        "sunday",
        "tomorrow",
        "today",
        "eod",
        "202",
        "jan",
        "feb",
        "mar",
        "apr",
        "may",
        "jun",
        "jul",
        "aug",
        "sep",
        "oct",
        "nov",
        "dec",
        "week",
        "month",
        "quarter",
    ]
    .iter()
    .any(|k| body.contains(k));

    let has_owner = [
        " will ", "i'll", "i will", "owns", "owner", "team", "taking ", "on it", "commits",
        "promised",
    ]
    .iter()
    .any(|k| body.contains(k));

    let has_substance = body.split_whitespace().count() >= 4;

    if !has_substance {
        return Some(make_oos(
            "Not enough detail yet",
            "What's the promise, who's taking it on, and when is it due?",
        ));
    }

    match (has_owner, has_deadline) {
        (true, true) => None,
        (true, false) => Some(make_oos(
            "No due date yet",
            "Got it — when should this be done by?",
        )),
        (false, true) => Some(make_oos(
            "No one is on the hook yet",
            "Got it — who's taking this on?",
        )),
        (false, false) => Some(make_oos(
            "Missing who's taking it on and when it's due",
            "Got it — who's taking this on, and when is it due?",
        )),
    }
}

fn make_oos(risk: &str, question: &str) -> Result<Forecast, InferenceError> {
    let risks = RiskList::new(vec![
        RiskDriver::parse(risk).map_err(pledge_domain::ForecastError::from)?,
    ])?;
    let adjustments =
        vec![Adjustment::parse(question).map_err(pledge_domain::ForecastError::from)?];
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
        push_risk(&mut risks, "no past track record on file yet")?;
    }

    let likelihood =
        if (past_slips && (vendor_dep || fixed_deadline || shared_staff)) || risks.len() >= 3 {
            let adj = if fixed_deadline {
                "Keep the fixed deadline and trim scope or add dedicated help"
            } else {
                "Add a 20-30% buffer before promising"
            };
            push_adj(&mut adjustments, adj)?;
            Likelihood::Low
        } else if !risks.is_empty() {
            if adjustments.is_empty() {
                let adj = if fixed_deadline {
                    "Keep the fixed deadline and agree on a smaller first step"
                } else {
                    "Check in a day early or add a small buffer before promising"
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
