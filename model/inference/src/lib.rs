pub mod mock;
pub mod openai_compat;

use async_trait::async_trait;
use pledge_domain::{Forecast, ForecastError, HttpStatusCode, ModelPrompt};
use thiserror::Error;

pub use mock::HeuristicMockClient;
pub use openai_compat::{OpenAiCompatClient, OpenAiCompatConfig};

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
