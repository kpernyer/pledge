use std::fmt::Write;

use crate::{CommitmentRecord, HistoryLimit, ProposalText};

/// System prompt aligned with `model/training/draft_job_description.json`.
pub const SYSTEM_PROMPT: &str = r#"You evaluate a proposed organizational commitment in two steps. A commitment is an undertaking an owner accepts, with an observable deliverable and a timing condition clear enough for someone else to rely on. Simple everyday individual promises (such as "Hans will send the Oslo Bank contract by Nov 30" or "Kenneth will email the revised quote by Friday") ARE valid, in-scope commitments — do NOT require contract templates, budgets, or project plans for simple individual promises.

Step 1 — Has a commitment actually been made? ONLY use "out_of_scope" if the owner, the basic action/deliverable, or the due date is genuinely missing or vague (e.g. "sometime next week", "we should improve onboarding"). When "out_of_scope", cite ONLY the specific missing element(s) in primary_risks and ask the smallest clarifying question in recommended_adjustments.

Step 2 — How likely is the owner to keep it? Once owner, action, and due date are present, forecast "high", "medium", or "low" for delivering the original scope by the original deadline at the agreed quality, scored as written before any adjustment. Overestimating likelihood on a risky commitment is worse than flagging risks on a healthy one. Weigh risk signals such as cutting quality/tests, shared staff, zero buffer, unverified vendor/external dependencies, fixed immovable deadlines, and missing prerequisites. Treat zero prior history as uncertainty (typically "medium" for a straightforward promise with no history, not "out_of_scope").

When recommending adjustments, respect fixed constraints (never suggest moving a fixed regulatory or external deadline; adjust scope, resources, buffer, or dependencies instead).

Respond with JSON only (no markdown fences), using these exact three keys:
- "success_likelihood": "high", "medium", "low", or "out_of_scope"
- "primary_risks": list of STRICTLY 0 to 3 short risk phrases grounded in the input (NEVER more than 3 items)
- "recommended_adjustments": list of 0 to 3 concrete adjustments or the smallest clarifying question (empty list when success_likelihood is "high" and no adjustment is needed)"#;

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
