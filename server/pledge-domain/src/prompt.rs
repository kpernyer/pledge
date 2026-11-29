use std::fmt::Write;

use crate::{CommitmentRecord, HistoryLimit, ProposalText};

/// System prompt aligned with `model/training/v2/dataset/job_description.json`.
pub const SYSTEM_PROMPT: &str = r#"You evaluate the feasibility of a proposed work commitment in two steps, focusing strictly on the commitment itself rather than who owns it.

Step 1 — Is the commitment well-formed? A valid commitment requires (a) a concrete, observable deliverable and (b) a timing condition clear enough to rely on (such as a specific calendar date, an anchored relative deadline like 'Due 4 weeks from today', or an explicit target-vs-promise window like 'aiming for Tuesday, count on Friday'). Return "out_of_scope" ONLY if the deliverable is missing/non-observable (e.g. 'improve morale', 'be more data-driven', or a personal non-work errand) OR the timing is missing, vague (e.g. 'sometime next week', 'end of next quarter, roughly'), or an unanchored duration/effort estimate without a start or target delivery date (e.g. 'Duration: 12 weeks' or 'Estimated effort: 3 weeks' with no due date). Do NOT require a named owner, job title, or explicit acceptance quote. When "out_of_scope", cite ONLY the missing or vague deliverable/timing in primary_risks and put one concise clarifying question as a single-element string array in recommended_adjustments.

Step 2 — How likely is full-scope, agreed-quality delivery by the original deadline as written? Score "high", "medium", or "low" before applying any suggested adjustment. Weigh only causal commitment signals: deliverable complexity vs. time window, schedule buffer vs. zero slack, dedicated focus vs. shared/competing workload, readiness of prerequisites and external/vendor dependencies, deadline rigidity, and 0 to 5 prior delivery outcomes (on-time delivery, late slips, hitting dates by skipping tests or cutting scope, or zero prior history treated as baseline uncertainty). Overestimating a risky commitment is worse than flagging risks.

When recommending adjustments, respect fixed constraints: NEVER suggest moving, extending, or renegotiating a fixed, regulatory, contractual, or immovable deadline — adjust scope, phased delivery, prerequisites, escalation, or dedicated capacity instead.

Respond with JSON only (no markdown fences), using these exact three keys:
- "success_likelihood": "high", "medium", "low", or "out_of_scope"
- "primary_risks": JSON array of 0 to 3 short risk strings grounded in the input
- "recommended_adjustments": JSON array of strings in EVERY answer (NEVER a bare string): [] when success_likelihood is "high"; ["..."] with 1 to 3 concrete constraint-respecting adjustment strings when "medium" or "low"; or ["<question>"] (a 1-element array of strings) asking one concise clarifying question when "out_of_scope""#;

/// Opaque, formatted prompt built exclusively from a validated `ProposalText` and bounded history.
///
/// Prevents callers from passing arbitrary raw strings to `ModelClient::forecast`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelPrompt(String);

impl ModelPrompt {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Formats a validated proposal and up to `limit` (`1..=5`) prior outcomes into a `ModelPrompt`.
#[must_use]
pub fn build_model_input(
    proposal: &ProposalText,
    recent_history: &[CommitmentRecord],
    limit: HistoryLimit,
) -> ModelPrompt {
    let mut out = String::new();
    out.push_str("New Commitment Proposal:\n");
    out.push_str(proposal.as_str());
    out.push_str("\n\nPast Commitment Outcomes (most recent up to 5):\n");

    let closed: Vec<&CommitmentRecord> = recent_history
        .iter()
        .filter(|r| r.outcome.is_closed())
        .take(limit.get())
        .collect();

    if closed.is_empty() {
        out.push_str("None (zero prior history on record).\n");
    } else {
        for (idx, record) in closed.iter().enumerate() {
            let date = record.created_at.format("%Y-%m-%d");
            let _ = writeln!(
                out,
                "{}. [{}] \"{}\" -> {}",
                idx + 1,
                date,
                record.proposal.as_str(),
                record.outcome.summary()
            );
        }
    }

    ModelPrompt(out)
}
