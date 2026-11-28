use async_trait::async_trait;
use pledge_domain::{
    DialogContext, EndpointUrl, Forecast, HttpStatusCode, ModelName, ModelPrompt, RequestTimeout,
    SYSTEM_PROMPT, SamplingTemperature, SmsBody,
};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use crate::{InferenceError, ModelClient, SmsComposer};

/// System prompt for the conversational SMS voice layer.
/// Keeps replies short, natural, and completely free of internal terminology.
pub const COMPOSER_SYSTEM_PROMPT: &str = "\
You write short, natural SMS replies (2-4 lines, under 320 characters) for Pledge, a commitment check-in assistant.\n\
Sound like a sharp, helpful colleague texting back — never like a form or bot.\n\
Rules:\n\
1. NEVER use internal jargon (no 'out_of_scope', 'deliverable', 'identifiable owner', 'step 1/3', 'Pledge check', or JSON).\n\
2. Preserve the exact likelihood judgment and any numbered adjustment options (1), 2), 3)) from the structured forecast.\n\
3. If asking who owns it, suggest 'you', any recent owner(s) listed, or 'someone else'.\n\
4. If asking when it's due, offer the suggested dates listed or another date.\n\
5. If a receiving party is named and confirmation wasn't already specified, briefly note you assume it's done once they confirm OK.\n\
6. End with one clear, easy next step (e.g., reply 1 to apply, text a tweak, YES to track as-is, or NO to drop).";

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
        let forecast = Forecast::parse_and_validate(&raw_content)?;
        Ok(forecast)
    }
}

#[async_trait]
impl SmsComposer for OpenAiCompatClient {
    async fn compose_reply(&self, ctx: &DialogContext) -> SmsBody {
        let url = self.config.base_url.join_path("/chat/completions");
        let user_prompt = ctx.build_composer_prompt();

        let payload = ChatCompletionRequest {
            model: self.config.model.as_str(),
            temperature: 0.4,
            messages: [
                ChatMessage {
                    role: "system",
                    content: COMPOSER_SYSTEM_PROMPT,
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
                    let bounded: String = raw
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
