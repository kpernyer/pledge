use std::fmt::Write as _;

use crate::{Adjustment, Forecast, Likelihood, ProposalText, RiskDriver, RiskList, SmsBody};

/// Evidence of whether an accountable owner has actually accepted a proposed undertaking,
/// kept strictly separate from conditional commitment feasibility scoring (`ADR-005`, `ADR-007`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcceptanceEvidence {
    /// Positive, non-negated undertaking evidence is present and no newer refusal/hedge overrides it.
    Confirmed,
    /// Input lacks positive undertaking evidence or ends in an unanswered request, negation,
    /// bare assignment, tentative hedge, or ambiguous gesture.
    Unconfirmed {
        reason: RiskDriver,
        clarifying_question: Adjustment,
    },
}

#[derive(Debug, Clone, Copy)]
enum ClauseSignal {
    Positive,
    Negative {
        reason: &'static str,
        question: &'static str,
    },
}

impl AcceptanceEvidence {
    /// Evaluates whether `proposal` carries positive, non-negated evidence of an undertaking.
    ///
    /// Default-closed: never assumes acceptance when neither an assignment tag nor an uncertainty
    /// phrase appears (e.g., `"Can you send the quote by Friday?"` or `"Send the quote by Friday"`
    /// remain `Unconfirmed`), and rejects negated verbs such as `"Owner: Ravi has not accepted"`.
    #[must_use]
    pub fn evaluate(proposal: &ProposalText) -> Self {
        // Normalize typographic apostrophes (`’` -> `'`) so `"I’ll"` and `"hasn’t"` match uniformly.
        let normalized = proposal.as_str().replace('\u{2019}', "'");
        let mut state: Option<ClauseSignal> = None;

        for raw_clause in split_clauses(&normalized) {
            let clause = raw_clause.trim();
            if clause.is_empty() {
                continue;
            }
            if let Some(neg) = detect_negative_clause(clause) {
                state = Some(neg);
                continue;
            }
            if has_positive_undertaking(clause) {
                state = Some(ClauseSignal::Positive);
            }
        }

        match state {
            Some(ClauseSignal::Positive) => Self::Confirmed,
            Some(ClauseSignal::Negative { reason, question }) => {
                build_unconfirmed(reason, question)
            }
            None => build_unconfirmed(
                "No accountable owner has accepted or committed to this work yet",
                "Who is committing to deliver this, and have they confirmed yes to the deadline?",
            ),
        }
    }

    #[must_use]
    pub const fn is_confirmed(&self) -> bool {
        matches!(self, Self::Confirmed)
    }

    /// Converts an `Unconfirmed` status into a schema-valid `OutOfScope` clarification `Forecast`.
    #[must_use]
    pub fn to_clarification_forecast(&self) -> Option<Forecast> {
        match self {
            Self::Confirmed => None,
            Self::Unconfirmed {
                reason,
                clarifying_question,
            } => {
                let risks = RiskList::new(vec![reason.clone()]).ok()?;
                Forecast::new(
                    Likelihood::OutOfScope,
                    risks,
                    vec![clarifying_question.clone()],
                )
                .ok()
            }
        }
    }

    /// Renders a conditional draft feasibility assessment clearly distinguished from an actual
    /// commitment forecast when owner acceptance is still unconfirmed.
    #[must_use]
    pub fn format_conditional_draft_sms(&self, draft_forecast: &Forecast) -> Option<SmsBody> {
        let Self::Unconfirmed {
            reason,
            clarifying_question,
        } = self
        else {
            return None;
        };

        let mut out = String::new();
        let badge = draft_forecast.success_likelihood().sms_badge();
        let _ = writeln!(
            out,
            "Draft feasibility (if accepted): {badge} — not yet a commitment ({reason})."
        );
        if let Some(first_risk) = draft_forecast.primary_risks().first() {
            let _ = writeln!(out, "Key execution risk if taken on: {first_risk}.");
        }
        let _ = write!(out, "{clarifying_question}");

        let bounded: String = out.chars().take(crate::primitives::MAX_SMS_CHARS).collect();
        SmsBody::parse(&bounded).ok()
    }
}

fn split_clauses(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        let is_sep = matches!(b, b'\n' | b';' | b'?')
            || ((b == b'.' || b == b'!') && bytes.get(i + 1).is_none_or(u8::is_ascii_whitespace));
        if is_sep {
            out.push(&text[start..=i]);
            start = i + 1;
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

const TENTATIVE: &[&str] = &[
    "see what she can do",
    "see what he can do",
    "see what they can do",
    "see what i can do",
    "let me check",
    "will confirm shortly",
    "get back to you",
    "check my board",
    "hoping to",
    "probably yes",
    "i'll try",
    "we'll try",
    "i'll check",
    "we'll check",
    "i will try",
    "we will try",
];

fn detect_negative_clause(clause: &str) -> Option<ClauseSignal> {
    let lower = clause.to_ascii_lowercase();

    // 1. Explicit negated acceptance / refusal (e.g. "Owner: Ravi has not accepted the task")
    let negated_acceptance = [
        "not accepted",
        "hasn't accepted",
        "haven't accepted",
        "never accepted",
        "not yet accepted",
        "didn't accept",
        "did not accept",
        "not agreed",
        "hasn't agreed",
        "haven't agreed",
        "not confirmed",
        "hasn't confirmed",
        "unconfirmed",
        "without accepting",
        "without confirming",
        "not committed",
        "not promised",
        "declined",
        "refused",
    ];
    if negated_acceptance.iter().any(|p| lower.contains(p)) {
        return Some(ClauseSignal::Negative {
            reason: "Owner has not accepted or confirmed the undertaking",
            question: "Has the owner explicitly agreed to deliver this scope by the stated deadline?",
        });
    }

    // 2. Unanswered requests / silence (e.g. Ravi's unanswered quote request)
    let unanswered = [
        "hasn't replied",
        "has not replied",
        "hasn't responded",
        "has not responded",
        "no reply",
        "without replying",
        "waiting for a reply",
        "unanswered",
    ];
    if unanswered.iter().any(|p| lower.contains(p)) {
        return Some(ClauseSignal::Negative {
            reason: "Owner acceptance is unconfirmed — request has not been answered yet",
            question: "Has the owner replied to confirm they accept this deliverable and deadline?",
        });
    }

    // 3. Non-verbal or ambiguous reactions (e.g. Tom's nod, emoji reactions)
    let ambiguous_gesture = [
        "nodded",
        "without saying yes or no",
        "thumbs-up",
        "thumbs up",
        "emoji",
    ];
    if ambiguous_gesture.iter().any(|p| lower.contains(p)) {
        return Some(ClauseSignal::Negative {
            reason: "Ambiguous gesture (nod or reaction) does not confirm acceptance of scope and deadline",
            question: "Did the owner explicitly confirm yes to the deliverable and deadline?",
        });
    }

    // 4. Tentative hedges / deferrals
    if TENTATIVE.iter().any(|p| lower.contains(p)) {
        return Some(ClauseSignal::Negative {
            reason: "Response is tentative rather than a confirmed commitment",
            question: "Can the owner confirm a firm commitment to the deliverable and deadline?",
        });
    }

    // 5. Direct unanswered request question (e.g. "Can you send the quote by Friday?")
    let trimmed = lower.trim_start_matches(|c: char| !c.is_alphanumeric());
    let is_request_question = clause.trim_end().ends_with('?')
        || trimmed.starts_with("can you ")
        || trimmed.starts_with("could you ")
        || trimmed.starts_with("would you ")
        || trimmed.starts_with("will you ");
    if is_request_question {
        return Some(ClauseSignal::Negative {
            reason: "Input is an unaccepted request question with no owner confirmation yet",
            question: "Has the recipient replied yes to confirm they are taking this on by the deadline?",
        });
    }

    // 6. Bare third-party assignment / planning-card owner tag without an acceptance verb in the clause
    let has_assignment_framing = lower.contains("was assigned")
        || lower.contains("assigned to")
        || lower.contains("proposed owner")
        || lower.contains("owner:");
    if has_assignment_framing && !has_positive_undertaking(clause) {
        return Some(ClauseSignal::Negative {
            reason: "Named or assigned owner has not confirmed acceptance",
            question: "Has the owner explicitly agreed to deliver this scope by the stated deadline?",
        });
    }

    None
}

fn has_positive_undertaking(clause: &str) -> bool {
    if clause.trim_end().ends_with('?') {
        return false;
    }

    let tokens: Vec<String> = clause
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-')
                .to_ascii_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect();

    if tokens.is_empty() {
        return false;
    }

    // Check first-person contractions & explicit reply openers ("i'll", "we'll", "yes")
    if tokens.as_slice() == ["yes", "i", "accept"] || tokens.as_slice() == ["yes", "i", "commit"] {
        return true;
    }

    for (idx, tok) in tokens.iter().enumerate() {
        if is_negated_or_infinitive(&tokens, idx) {
            continue;
        }

        // First-person contraction ("I'll", "we'll")
        if matches!(tok.as_str(), "i'll" | "we'll")
            && tokens.get(idx + 1).is_some_and(|n| {
                !matches!(
                    n.as_str(),
                    "not" | "never" | "maybe" | "probably" | "try" | "check" | "see"
                )
            })
        {
            return true;
        }

        // Explicit commitment / acceptance verbs (excluding infinitive "to confirm/accept/agree")
        if matches!(
            tok.as_str(),
            "accepted"
                | "accepts"
                | "agreed"
                | "confirmed"
                | "committed"
                | "commits"
                | "promised"
                | "promises"
        ) {
            return true;
        }

        // Active ownership declarations: "<Owner> owns ...", "<Owner> takes it"
        if tok == "owns" && idx >= 1 && !is_non_owner_subject(&tokens[idx - 1]) {
            return true;
        }
        if tok == "takes"
            && idx >= 1
            && tokens
                .get(idx + 1)
                .is_some_and(|n| n == "it" || n == "this")
            && !is_non_owner_subject(&tokens[idx - 1])
        {
            return true;
        }

        // Declarative "<Owner / I / we / team> will <action-verb>"
        if tok == "will"
            && idx >= 1
            && idx + 1 < tokens.len()
            && !is_non_owner_subject(&tokens[idx - 1])
            && !matches!(
                tokens[idx + 1].as_str(),
                "confirm" | "check" | "see" | "try" | "not" | "never" | "maybe" | "probably"
            )
        {
            return true;
        }
    }

    let lower = clause.to_ascii_lowercase();
    (lower.contains("you can count on") || lower.contains("count on me"))
        && !lower.contains("not ")
        && !lower.contains("can't")
}

fn is_negated_or_infinitive(tokens: &[String], idx: usize) -> bool {
    // Reject infinitive complements ("ask Ravi to confirm", "need to accept", "waiting to agree")
    if idx >= 1 && tokens[idx - 1] == "to" {
        return true;
    }

    let negators = [
        "not",
        "never",
        "no",
        "neither",
        "nor",
        "without",
        "unconfirmed",
        "unclear",
        "whether",
        "if",
        "unless",
        "hasn't",
        "haven't",
        "hadn't",
        "didn't",
        "doesn't",
        "don't",
        "won't",
        "wouldn't",
        "can't",
        "cannot",
        "couldn't",
        "isn't",
        "aren't",
    ];
    let window_start = idx.saturating_sub(4);
    tokens[window_start..idx]
        .iter()
        .any(|prev| negators.contains(&prev.as_str()))
}

fn is_non_owner_subject(prev: &str) -> bool {
    matches!(
        prev,
        "who"
            | "what"
            | "which"
            | "that"
            | "it"
            | "this"
            | "there"
            | "you"
            | "someone"
            | "anybody"
            | "anyone"
            | "nobody"
    )
}

fn build_unconfirmed(reason: &'static str, question: &'static str) -> AcceptanceEvidence {
    let parsed_reason = RiskDriver::parse(reason).unwrap_or_else(|_| unreachable!());
    let parsed_question = Adjustment::parse(question).unwrap_or_else(|_| unreachable!());
    AcceptanceEvidence::Unconfirmed {
        reason: parsed_reason,
        clarifying_question: parsed_question,
    }
}
