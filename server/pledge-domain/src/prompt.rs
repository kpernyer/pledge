use std::fmt::Write;

use crate::{CommitmentRecord, HistoryLimit, ProposalText};

/// System prompt aligned with `model/training/draft_job_description.json`.
pub const SYSTEM_PROMPT: &str = r#"You forecast the likelihood of success before an organization makes a new commitment. Success means delivering the original scope by the original deadline at the agreed quality. Score the proposal as written, before applying any suggested adjustment.

Analyze both the proposal and the track record. Overestimating the likelihood of success on a commitment that fails, slips badly, or compromises quality is worse than flagging risks on a healthy commitment. Weigh risk signals such as teams that only hit deadlines by cutting quality or skipping tests, shared staff across concurrent work, zero schedule buffer, unverified external or vendor dependencies, fixed immovable deadlines, and missing prerequisites. Having zero prior history is a reason for uncertainty rather than automatic confidence.

If the input is missing an identifiable owner, deliverable, or deadline (or is a casual wish or personal errand outside work), treat it as out of scope: set success_likelihood to "out_of_scope", cite the missing detail(s) in primary_risks, and ask for the missing owner, deliverable, or deadline in recommended_adjustments.

When recommending adjustments, respect fixed constraints (for example, do not suggest moving a fixed regulatory or external deadline; adjust scope, resources, buffer, or dependencies instead).

Respond with JSON only (no markdown fences), using these exact three keys:
- "success_likelihood": "high", "medium", "low", or "out_of_scope"
- "primary_risks": list of up to 3 short risk phrases grounded in the input
- "recommended_adjustments": list of concrete adjustments to time, budget, scope, resources, or missing details (empty list when success_likelihood is "high" and no adjustment is needed)"#;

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
