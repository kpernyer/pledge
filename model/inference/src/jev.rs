//! SMS-only clarification reader. The request type accepts just the active draft.
use std::time::Duration;

use pledge_domain::{EndpointUrl, ProposalText, WorkSize};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone)]
pub struct JevReader {
    http: Client,
    endpoint: EndpointUrl,
    key: String,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftGap {
    Timing,
    Output,
    Both,
    Other,
}

#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub gap: Option<DraftGap>,
    pub size: WorkSize,
}

#[derive(Deserialize)]
struct Choice<T> {
    choice: T,
}

#[derive(Deserialize)]
struct Answers {
    label: Choice<pledge_domain::Likelihood>,
    gap: Choice<DraftGap>,
    size: Choice<WorkSize>,
}

#[derive(Deserialize)]
struct Response {
    answers: Answers,
}

impl JevReader {
    pub fn new(endpoint: EndpointUrl, key: String) -> Result<Self, reqwest::Error> {
        Ok(Self {
            http: Client::builder().timeout(Duration::from_secs(12)).build()?,
            endpoint,
            key,
        })
    }

    pub async fn read(&self, draft: &ProposalText) -> Option<Reading> {
        // Keep phone-like strings in the draft on this machine as well as envelope metadata.
        // Skip the remote read if a consecutive group of digits/separators resembles a phone.
        if draft
            .as_str()
            .split(|c: char| !c.is_ascii_digit() && !matches!(c, '+' | '-' | '(' | ')' | ' ' | '.'))
            .any(|run| run.bytes().filter(u8::is_ascii_digit).count() >= 9)
        {
            return None;
        }
        let label: Value = serde_json::from_str(include_str!("jev_question.json")).ok()?;
        let request = json!({
            "model":"jev-latest", "state":{"commitment_brief":draft.as_str()},
            "questions":{
                "label":label,
                "gap":{"type":"choice","instructions":"Considering the latest clarification in the draft, what still prevents assessing the brief? An effort estimate alone is not a deadline. Ignore owner acceptance here.","criteria":{"timing":"Only dependable timing is missing","output":"Only the observable result is missing","both":"Both timing and observable result are missing","other":"Complete, or a non-work request"}},
                "size":{"type":"choice","instructions":"Estimate the effort for the whole deliverable, including dependencies. These are tentative scheduling suggestions.","criteria":{"quick":"A short individual action such as sending an existing document","standard":"Several workdays of preparation or review","project":"Multi-week work or coordinated delivery"}}
            }
        });
        let result = self
            .http
            .post(self.endpoint.as_str())
            .bearer_auth(&self.key)
            .json(&request)
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .json::<Response>()
            .await
            .ok()?
            .answers;
        Some(Reading {
            gap: (result.label.choice == pledge_domain::Likelihood::OutOfScope)
                .then_some(result.gap.choice),
            size: result.size.choice,
        })
    }
}
