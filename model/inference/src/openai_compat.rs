use async_trait::async_trait;
use pledge_domain::{
    DialogContext, EndpointUrl, Forecast, HttpStatusCode, ModelName, ModelPrompt, RequestTimeout,
    SYSTEM_PROMPT, SamplingTemperature, SmsBody,
};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use crate::{InferenceError, ModelClient, SmsComposer};

/// System prompt for the SMS voice layer when asking a clarifying question.
pub const COMPOSER_CLARIFICATION_PROMPT: &str = "\
You write a single short, friendly SMS (1-2 sentences, under 220 characters) as a helpful colleague.\n\
Ask ONLY for the missing detail(s) listed — never repeat details the user already gave.\n\
STRICT RULES:\n\
- NEVER say 'out of scope', 'out_of_scope', 'deliverable', 'identifiable owner', 'step 1/3', or JSON.\n\
- NEVER include numbered lists (1), 2), 3)) and NEVER say 'Reply YES' or 'Reply 1'.\n\
- If asking who owns it, suggest the exact owner options given (e.g. 'you, Hans, or someone else').\n\
- If asking when it's due, suggest the exact date options given or another date.\n\
- If a default confirmation assumption is given, mention it in a few words.";

/// System prompt for the SMS voice layer when presenting a forecast.
pub const COMPOSER_SYSTEM_PROMPT: &str = "\
You write a short, natural SMS reply (2-4 lines, under 320 characters) as a helpful colleague.\n\
STRICT RULES:\n\
- NEVER say 'out_of_scope', 'deliverable', 'Pledge check', or JSON.\n\
- Keep the exact outlook (high, medium, or low) and the exact numbered options 1), 2), 3) if present.\n\
- If outlook is high, keep it to one line and ask to reply YES to track it.\n\
- If outlook is medium or low with numbered options, end with: Reply 1 (or 1-N) to apply, text a tweak, YES to track as-is, or NO to drop.";

/// Validated configuration for an OpenAI-compatible local inference server
/// (`mlx_lm.server`, `llama-server`, `ollama`, `vllm`, etc.).
#[derive(Debug, Clone)]
pub struct OpenAiCompatConfig {
    pub base_url: EndpointUrl,
    pub model: ModelName,
    pub api_key: Option<String>,
    pub timeout: RequestTimeout,
    pub temperature: SamplingTemperature,
}

/// Calls `/chat/completions` on any OpenAI-compatible local model server.
#[derive(Debug, Clone)]
pub struct OpenAiCompatClient {
    http: Client,
    config: OpenAiCompatConfig,
}

impl OpenAiCompatClient {
    pub fn new(config: OpenAiCompatConfig) -> Result<Self, InferenceError> {
        let http = Client::builder()
            .timeout(config.timeout.as_duration())
            .build()?;
        Ok(Self { http, config })
    }
}

#[derive(Serialize)]
struct ChatCompletionRequest<'a> {
    model: &'a str,
    temperature: f32,
    messages: [ChatMessage<'a>; 2],
}

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatChoiceMessage,
}

#[derive(Deserialize)]
struct ChatChoiceMessage {
    content: Option<String>,
}

#[async_trait]
impl ModelClient for OpenAiCompatClient {
    fn backend_name(&self) -> String {
        format!(
            "openai-compat:{}@{}",
            self.config.model, self.config.base_url
        )
    }

    async fn forecast(&self, prompt: &ModelPrompt) -> Result<Forecast, InferenceError> {
        let url = self.config.base_url.join_path("/chat/completions");

        let payload = ChatCompletionRequest {
            model: self.config.model.as_str(),
            temperature: self.config.temperature.get(),
            messages: [
                ChatMessage {
                    role: "system",
                    content: SYSTEM_PROMPT,
                },
                ChatMessage {
                    role: "user",
                    content: prompt.as_str(),
                },
            ],
        };

        let mut req = self.http.post(&url).json(&payload);
        if let Some(key) = &self.config.api_key {
            req = req.bearer_auth(key);
        }

        let resp = req.send().await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            let code = HttpStatusCode::new(status.as_u16())
                .unwrap_or_else(|_| HttpStatusCode::new(500).unwrap_or_else(|_| unreachable!()));
            return Err(InferenceError::UpstreamStatus { status: code, body });
        }

        let parsed: ChatCompletionResponse = resp.json().await?;
        let raw_content = parsed
            .choices
            .into_iter()
            .next()
            .and_then(|c| c.message.content)
            .ok_or(InferenceError::EmptyCompletion)?;

        debug!(raw_content = %raw_content, "received completion from local model");
        let cleaned = strip_think_blocks(&raw_content);
        let forecast = Forecast::parse_and_validate(cleaned)?;
        Ok(forecast)
    }
}

/// Strips `<think>...</think>` reasoning blocks emitted by reasoning models (e.g. Qwen3.5)
/// so internal chain-of-thought never breaks JSON parsing or leaks into an SMS reply.
#[must_use]
pub fn strip_think_blocks(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(after_close) = trimmed.rsplit_once("</think>").map(|(_, rest)| rest.trim())
        && !after_close.is_empty()
    {
        return after_close;
    }
    trimmed
}

#[async_trait]
impl SmsComposer for OpenAiCompatClient {
    async fn compose_reply(&self, ctx: &DialogContext) -> SmsBody {
        let url = self.config.base_url.join_path("/chat/completions");
        let user_prompt = ctx.build_composer_prompt();
        let system_prompt =
            if ctx.forecast.success_likelihood() == pledge_domain::Likelihood::OutOfScope {
                COMPOSER_CLARIFICATION_PROMPT
            } else {
                COMPOSER_SYSTEM_PROMPT
            };

        let payload = ChatCompletionRequest {
            model: self.config.model.as_str(),
            temperature: 0.3,
            messages: [
                ChatMessage {
                    role: "system",
                    content: system_prompt,
                },
                ChatMessage {
                    role: "user",
                    content: &user_prompt,
                },
            ],
        };

        let mut req = self.http.post(&url).json(&payload);
        if let Some(key) = &self.config.api_key {
            req = req.bearer_auth(key);
        }

        match req.send().await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(parsed) = resp.json::<ChatCompletionResponse>().await
                    && let Some(raw) = parsed
                        .choices
                        .into_iter()
                        .next()
                        .and_then(|c| c.message.content)
                {
                    let cleaned = strip_think_blocks(&raw);
                    let bounded: String = cleaned
                        .trim()
                        .chars()
                        .take(pledge_domain::primitives::MAX_SMS_CHARS)
                        .collect();
                    if let Ok(body) = SmsBody::parse(&bounded) {
                        return body;
                    }
                }
                warn!("LLM SMS composer returned empty/unparseable content; using fallback");
                ctx.compose_fallback()
            }
            Ok(resp) => {
                warn!(status = %resp.status(), "LLM SMS composer returned non-2xx; using fallback");
                ctx.compose_fallback()
            }
            Err(err) => {
                warn!(error = %err, "LLM SMS composer request failed; using fallback");
                ctx.compose_fallback()
            }
        }
    }
}
