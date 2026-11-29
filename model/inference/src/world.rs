use async_trait::async_trait;
use pledge_domain::{EndpointUrl, RequestTimeout, SearchQuery, SmsBody};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::{InferenceError, OpenAiCompatClient};

const WORLD_SMS_SYSTEM_PROMPT: &str = "\
You answer open-world SMS questions concisely and accurately in 1-3 short sentences (strictly under 280 characters).\n\
STRICT RULES:\n\
- Give the direct factual answer immediately in plain text (no markdown headers, no JSON, no bullet walls).\n\
- If web search context is provided, ground your answer in those facts.\n\
- Never invent commitments or ask who owns a task.";

/// Grounded snippet retrieved from the Tavily Search API.
#[derive(Debug, Clone)]
pub struct TavilySearchHit {
    pub answer: Option<String>,
    pub snippets: Vec<String>,
}

/// Real-time web search client backed by Tavily (`POST /search`).
#[derive(Debug, Clone)]
pub struct TavilyClient {
    http: Client,
    base_url: EndpointUrl,
    api_key: String,
}

impl TavilyClient {
    pub fn new(base_url: EndpointUrl, api_key: String) -> Result<Self, InferenceError> {
        let timeout = RequestTimeout::from_duration(std::time::Duration::from_secs(10))
            .unwrap_or(RequestTimeout::DEFAULT_TRANSPORT);
        let http = Client::builder().timeout(timeout.as_duration()).build()?;
        Ok(Self {
            http,
            base_url,
            api_key,
        })
    }

    pub async fn search(&self, query: &SearchQuery) -> Option<TavilySearchHit> {
        let url = self.base_url.join_path("/search");
        let payload = TavilySearchRequest {
            query: query.as_str(),
            search_depth: "basic",
            max_results: 3,
            include_answer: true,
        };

        let resp = match self
            .http
            .post(&url)
            .bearer_auth(&self.api_key)
            .json(&payload)
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                warn!(status = %r.status(), "Tavily search returned non-2xx; falling back to model knowledge");
                return None;
            }
            Err(err) => {
                warn!(error = %err, "Tavily search failed; falling back to model knowledge");
                return None;
            }
        };

        let parsed: TavilySearchResponse = resp.json().await.ok()?;
        let snippets = parsed
            .results
            .into_iter()
            .take(3)
            .map(|item| {
                let compact: String = item.content.chars().take(240).collect();
                format!("{}: {}", item.title, compact.trim())
            })
            .collect();

        Some(TavilySearchHit {
            answer: parsed
                .answer
                .map(|a| a.trim().to_string())
                .filter(|a| !a.is_empty()),
            snippets,
        })
    }
}

#[derive(Serialize)]
struct TavilySearchRequest<'a> {
    query: &'a str,
    search_depth: &'static str,
    max_results: u8,
    include_answer: bool,
}

#[derive(Deserialize)]
struct TavilySearchResponse {
    #[serde(default)]
    answer: Option<String>,
    #[serde(default)]
    results: Vec<TavilyResultItem>,
}

#[derive(Deserialize)]
struct TavilyResultItem {
    #[serde(default)]
    title: String,
    #[serde(default)]
    content: String,
}

/// Side-effect-free open-world question responder so the SMS interchange is never surprised
/// by external lookups (e.g. `"Find information about IKEA"`, `"What is the capital of Botswana?"`).
#[async_trait]
pub trait WorldKnowledgeClient: Send + Sync {
    fn provider_summary(&self) -> String;

    async fn answer_sms(&self, query: &SearchQuery) -> SmsBody;
}

/// Deterministic offline fallback used in unit/property tests or when no model/search is configured.
#[derive(Debug, Default, Clone, Copy)]
pub struct FallbackWorldKnowledgeClient;

#[async_trait]
impl WorldKnowledgeClient for FallbackWorldKnowledgeClient {
    fn provider_summary(&self) -> String {
        "offline-fallback".to_string()
    }

    async fn answer_sms(&self, query: &SearchQuery) -> SmsBody {
        fallback_world_sms(query, None)
    }
}

/// Layered open-world SMS responder combining:
/// 1. **Tavily** real-time web search (when `TAVILY_API_KEY` is set)
/// 2. **Google Gemini 4** live synthesis (when `GEMINI_API_KEY` is set)
/// 3. **Local `Qwen3.5-4B`** synthesis (offline fallback with zero internet!)
#[derive(Debug, Clone)]
pub struct LiveWorldKnowledgeClient {
    tavily: Option<TavilyClient>,
    gemini: Option<OpenAiCompatClient>,
    local_qwen: Option<OpenAiCompatClient>,
}

impl LiveWorldKnowledgeClient {
    #[must_use]
    pub const fn new(
        tavily: Option<TavilyClient>,
        gemini: Option<OpenAiCompatClient>,
        local_qwen: Option<OpenAiCompatClient>,
    ) -> Self {
        Self {
            tavily,
            gemini,
            local_qwen,
        }
    }
}

#[async_trait]
impl WorldKnowledgeClient for LiveWorldKnowledgeClient {
    fn provider_summary(&self) -> String {
        let mut parts = Vec::new();
        if self.tavily.is_some() {
            parts.push("Tavily");
        }
        if self.gemini.is_some() {
            parts.push("Gemini-4");
        }
        if self.local_qwen.is_some() {
            parts.push("Local-Qwen");
        }
        if parts.is_empty() {
            "offline-fallback".to_string()
        } else {
            parts.join("+")
        }
    }

    async fn answer_sms(&self, query: &SearchQuery) -> SmsBody {
        let web_hit = match &self.tavily {
            Some(client) => client.search(query).await,
            None => None,
        };

        let user_prompt = build_world_user_prompt(query, web_hit.as_ref());

        if let Some(gemini) = &self.gemini
            && let Ok(text) = gemini
                .complete_plain(WORLD_SMS_SYSTEM_PROMPT, &user_prompt, 220, 0.2)
                .await
            && let Some(body) = sanitize_sms_answer(&text)
        {
            return body;
        }

        if let Some(local) = &self.local_qwen
            && let Ok(text) = local
                .complete_plain(WORLD_SMS_SYSTEM_PROMPT, &user_prompt, 200, 0.1)
                .await
            && let Some(body) = sanitize_sms_answer(&text)
        {
            return body;
        }

        fallback_world_sms(query, web_hit.as_ref())
    }
}

fn build_world_user_prompt(query: &SearchQuery, hit: Option<&TavilySearchHit>) -> String {
    let Some(hit) = hit else {
        return format!("Question: {}", query.as_str());
    };
    let mut out = format!("Question: {}\n\nWeb search context:\n", query.as_str());
    if let Some(ans) = &hit.answer {
        out.push_str("Summary: ");
        out.push_str(ans);
        out.push('\n');
    }
    for s in &hit.snippets {
        out.push_str("- ");
        out.push_str(s);
        out.push('\n');
    }
    out
}

fn sanitize_sms_answer(raw: &str) -> Option<SmsBody> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bounded: String = trimmed.chars().take(320).collect();
    SmsBody::parse(&bounded).ok()
}

fn fallback_world_sms(query: &SearchQuery, hit: Option<&TavilySearchHit>) -> SmsBody {
    if let Some(hit) = hit {
        if let Some(ans) = &hit.answer
            && let Some(body) = sanitize_sms_answer(ans)
        {
            return body;
        }
        if let Some(first) = hit.snippets.first()
            && let Some(body) = sanitize_sms_answer(first)
        {
            return body;
        }
    }
    let msg = format!(
        "Quick lookup note for \"{}\": live web/model lookup is offline right now, so I kept your commitments untouched.",
        query.as_str()
    );
    let bounded: String = msg.chars().take(320).collect();
    SmsBody::parse(&bounded).unwrap_or_else(|_| {
        SmsBody::parse("Quick lookup is offline right now; your commitments are untouched.")
            .unwrap_or_else(|_| unreachable!())
    })
}
