pub mod stdout;
pub mod vonage;

use async_trait::async_trait;
use pledge_domain::{
    HttpStatusCode, OtpCode, PhoneNumber, PrimitiveError, ProviderMessageId, SmsBody,
    VerifyRequestId,
};
use thiserror::Error;

pub use stdout::StdoutTransport;
pub use vonage::{
    VonageAuth, VonageChannel, VonageConfig, VonageInboundWebhook, VonageMessagesClient,
    VonageStatusWebhook, VonageVerifyV2Client, VonageVerifyV2Config, verify_vonage_webhook_jwt,
};

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("HTTP error calling messaging transport: {0}")]
    Http(#[from] reqwest::Error),
    #[error("messaging provider rejected request (HTTP {status}): {body}")]
    ProviderRejected {
        status: HttpStatusCode,
        body: String,
    },
    #[error("messaging provider returned an invalid identifier: {0}")]
    InvalidProviderResponse(#[from] PrimitiveError),
    #[error("invalid Vonage webhook signature: {0}")]
    InvalidWebhookSignature(String),
}

/// Outbound message to send to a user over the active transport (SMS, Telegram, Signal, etc.).
#[derive(Debug, Clone)]
pub struct OutboundMessage {
    pub to: PhoneNumber,
    pub body: SmsBody,
}

/// Receipt returned by the transport provider after accepting an outbound message.
#[derive(Debug, Clone)]
pub struct MessageReceipt {
    pub provider_message_id: ProviderMessageId,
}

/// Transport-agnostic messaging interface.
///
/// Vonage SMS is the flagship single-standard implementation; Telegram or Signal adapters
/// can implement this same trait without touching domain or session logic.
#[async_trait]
pub trait Transport: Send + Sync {
    fn transport_name(&self) -> &'static str;

    async fn send(&self, msg: OutboundMessage) -> Result<MessageReceipt, TransportError>;
}

/// Provider-backed two-factor authentication (2FA) verifier (e.g. Vonage Verify v2 API).
#[async_trait]
pub trait TwoFactorVerifier: Send + Sync {
    /// Initiates a 2FA verification workflow for `to` and returns the provider `VerifyRequestId`.
    async fn start_verification(&self, to: &PhoneNumber)
    -> Result<VerifyRequestId, TransportError>;

    /// Checks a user-submitted 6-digit `OtpCode` against `request_id`.
    /// Returns `Ok(true)` if verified, `Ok(false)` if wrong/expired, or `Err` on upstream failure.
    async fn check_code(
        &self,
        request_id: &VerifyRequestId,
        code: &OtpCode,
    ) -> Result<bool, TransportError>;
}
