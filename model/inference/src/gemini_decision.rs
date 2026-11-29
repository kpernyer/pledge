use pledge_domain::{EndpointUrl, RequestTimeout};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::InferenceError;

/// Live intent classification returned by Google's zero-output-token `gemini-decision-1` model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmsLiveIntent {
    /// Workplace promise, deliverable, owner/deadline follow-up, or negotiation.
    Commitment,
    /// Factual lookup, company/counterparty research, or general world-knowledge question.
    WorldQuestion,
}

/// Calls `POST /v1beta/decisions` (`models/gemini-decision-1`) for sub-250ms, zero-output-token
/// SMS intent routing on the live core path.
#[derive(Debug, Clone)]
pub struct GeminiDecisionClient {
    http: Client,
    endpoint: EndpointUrl,
    api_key: String,
}

impl GeminiDecisionClient {
    pub fn new(endpoint: EndpointUrl, api_key: String) -> Result<Self, InferenceError> {
        let timeout = RequestTimeout::from_duration(std::time::Duration::from_secs(6))
            .unwrap_or(RequestTimeout::DEFAULT_TRANSPORT);
        let http = Client::builder().timeout(timeout.as_duration()).build()?;
        Ok(Self {
            http,
            endpoint,
            api_key,
        })
    }

    /// Classifies an incoming SMS turn as a commitment turn vs. an open-world lookup question.
    /// Returns `None` if offline or upstream fails so local deterministic rules take over seamlessly.
    pub async fn classify_sms_intent(&self, raw_text: &str) -> Option<SmsLiveIntent> {
        let sep = if self.endpoint.as_str().contains('?') {
            '&'
        } else {
            '?'
        };
        let url = format!("{}{sep}key={}", self.endpoint.as_str(), self.api_key);
        let payload = DecisionRequest {
            model: "models/gemini-decision-1",
            input: raw_text,
            questions: IntentQuestions {
                intent: ChoiceQuestion {
                    kind: "choice",
                    instructions: "Classify this incoming SMS to a workplace commitment-tracking assistant. Choose world_question ONLY if the user is asking a general factual question or requesting external company/topic information rather than making, updating, or discussing a work task or promise.",
                    criteria: IntentCriteria {
                        world_question: "General knowledge question, encyclopedic fact (capitals, geography, dates, definitions), or request to look up external information about a company or topic.",
                        commitment: "Workplace task, deliverable, promise, owner assignment, deadline reply, status check, or scheduling update.",
                    },
                },
            },
        };

        let resp = match self.http.post(&url).json(&payload).send().await {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                warn!(status = %r.status(), "gemini-decision-1 returned non-2xx; falling back to local rules");
                return None;
            }
            Err(err) => {
                warn!(error = %err, "gemini-decision-1 unreachable; falling back to local rules");
                return None;
            }
        };

        let parsed: DecisionResponse = resp.json().await.ok()?;
        let answer = parsed.answers.intent;
        if answer.choice == "world_question" && answer.confidence >= 0.70 {
            Some(SmsLiveIntent::WorldQuestion)
        } else {
            Some(SmsLiveIntent::Commitment)
        }
    }
}

#[derive(Serialize)]
struct DecisionRequest<'a> {
    model: &'static str,
    input: &'a str,
    questions: IntentQuestions,
}

#[derive(Serialize)]
struct IntentQuestions {
    intent: ChoiceQuestion,
}

#[derive(Serialize)]
struct ChoiceQuestion {
    #[serde(rename = "type")]
    kind: &'static str,
    instructions: &'static str,
    criteria: IntentCriteria,
}

#[derive(Serialize)]
struct IntentCriteria {
    world_question: &'static str,
    commitment: &'static str,
}

#[derive(Deserialize)]
struct DecisionResponse {
    answers: DecisionAnswers,
}

#[derive(Deserialize)]
struct DecisionAnswers {
    intent: ChoiceAnswer,
}

#[derive(Deserialize)]
struct ChoiceAnswer {
    choice: String,
    #[serde(default)]
    confidence: f64,
}
