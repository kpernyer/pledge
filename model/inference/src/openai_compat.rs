use async_trait::async_trait;
use pledge_domain::{
    EndpointUrl, Forecast, HttpStatusCode, ModelName, ModelPrompt, RequestTimeout, SYSTEM_PROMPT,
    SamplingTemperature,
};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tracing::debug;

use crate::{InferenceError, ModelClient};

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
