pub mod gemini_decision;
pub mod jev;
pub mod mock;
pub mod openai_compat;
pub mod world;

use async_trait::async_trait;
use pledge_domain::{DialogContext, Forecast, ForecastError, HttpStatusCode, ModelPrompt, SmsBody};
use thiserror::Error;

pub use gemini_decision::{GeminiDecisionClient, SmsLiveIntent};
pub use mock::HeuristicMockClient;
pub use openai_compat::{
    COMPOSER_SYSTEM_PROMPT, FallbackChainComposer, OpenAiCompatClient, OpenAiCompatConfig,
    strip_think_blocks,
};
pub use world::{
    FallbackWorldKnowledgeClient, LiveWorldKnowledgeClient, TavilyClient, TavilySearchHit,
    WorldKnowledgeClient,
};

#[derive(Debug, Error)]
pub enum InferenceError {
    #[error("HTTP request to local model failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("local model returned HTTP {status}: {body}")]
    UpstreamStatus {
        status: HttpStatusCode,
        body: String,
    },
    #[error("local model returned an empty completion")]
    EmptyCompletion,
    #[error("local model output violated forecast schema: {0}")]
    InvalidForecast(#[from] ForecastError),
}

/// Abstraction over any decision-forecasting model backend.
///
/// Accepts only a formatted `ModelPrompt` (never a raw `&str`).
#[async_trait]
pub trait ModelClient: Send + Sync {
    /// Human-readable backend description for `/health` and logs.
    fn backend_name(&self) -> String;

    /// Forecasts the likelihood of success for a formatted proposal + history prompt.
    async fn forecast(&self, prompt: &ModelPrompt) -> Result<Forecast, InferenceError>;
}

/// Composes natural, jargon-free conversational SMS replies from a structured `DialogContext`.
///
/// Always returns a validated `SmsBody` (falling back to deterministic phrasing if an LLM call fails).
#[async_trait]
pub trait SmsComposer: Send + Sync {
    async fn compose_reply(&self, ctx: &DialogContext) -> SmsBody;
}

/// Deterministic zero-network SMS composer using `DialogContext::compose_fallback`.
#[derive(Debug, Default, Clone, Copy)]
pub struct FallbackSmsComposer;

#[async_trait]
impl SmsComposer for FallbackSmsComposer {
    async fn compose_reply(&self, ctx: &DialogContext) -> SmsBody {
        ctx.compose_fallback()
    }
}
