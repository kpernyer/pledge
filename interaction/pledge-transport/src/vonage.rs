use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac};
use pledge_domain::{
    EndpointUrl, HttpStatusCode, OtpCode, PhoneNumber, ProviderMessageId, RequestTimeout,
    SmsSender, VerifyRequestId,
};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::info;

use crate::{MessageReceipt, OutboundMessage, Transport, TransportError, TwoFactorVerifier};

/// Authentication method for the Vonage Messages API v1.
#[derive(Debug, Clone)]
pub enum VonageAuth {
    /// Bearer JWT signed with your Vonage Application private key.
    BearerJwt(String),
    /// HTTP Basic auth using `VONAGE_API_KEY` and `VONAGE_API_SECRET`.
    Basic { api_key: String, api_secret: String },
}

/// Supported Vonage Messages API v1 channels (`sms` for production SMS, `whatsapp` for 2-way sandbox).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VonageChannel {
    #[default]
    Sms,
    Whatsapp,
}

impl VonageChannel {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sms => "sms",
            Self::Whatsapp => "whatsapp",
        }
    }

    #[must_use]
    pub const fn transport_name(self) -> &'static str {
        match self {
            Self::Sms => "vonage-messages-sms",
            Self::Whatsapp => "vonage-messages-whatsapp",
        }
    }
}

/// Validated configuration for the Vonage Messages API client.
#[derive(Debug, Clone)]
pub struct VonageConfig {
    /// Base URL, e.g. `https://api.nexmo.com` (production) or `https://messages-sandbox.nexmo.com` (sandbox).
    pub base_url: EndpointUrl,
    /// Messaging channel (`sms` or `whatsapp`).
    pub channel: VonageChannel,
    /// Sender phone number (2-way) or alphanumeric sender ID (1-way, e.g. `"Vonage APIs"` / `"Pledge"`).
    pub from_sender: SmsSender,
    pub auth: VonageAuth,
    pub timeout: RequestTimeout,
}

/// Vonage Messages API v1 SMS transport (`POST /v1/messages`).
#[derive(Debug, Clone)]
pub struct VonageMessagesClient {
    http: Client,
    config: VonageConfig,
}

impl VonageMessagesClient {
    pub fn new(config: VonageConfig) -> Result<Self, TransportError> {
        let http = Client::builder()
            .timeout(config.timeout.as_duration())
            .build()?;
        Ok(Self { http, config })
    }
}

#[derive(Serialize)]
struct VonageSmsRequest<'a> {
    message_type: &'static str,
    channel: &'static str,
    from: &'a str,
    to: &'a str,
    text: &'a str,
}

#[derive(Deserialize)]
struct VonageSmsResponse {
    message_uuid: String,
}

#[async_trait]
impl Transport for VonageMessagesClient {
    fn transport_name(&self) -> &'static str {
        self.config.channel.transport_name()
    }

    async fn send(&self, msg: OutboundMessage) -> Result<MessageReceipt, TransportError> {
        let url = self.config.base_url.join_path("/v1/messages");
        let payload = VonageSmsRequest {
            message_type: "text",
            channel: self.config.channel.as_str(),
            from: self.config.from_sender.as_str(),
            to: msg.to.as_str(),
            text: msg.body.as_str(),
        };

        let mut req = self.http.post(&url).json(&payload);
        req = match &self.config.auth {
            VonageAuth::BearerJwt(jwt) => req.bearer_auth(jwt),
            VonageAuth::Basic {
                api_key,
                api_secret,
            } => req.basic_auth(api_key, Some(api_secret)),
        };

        let resp = req.send().await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            let code = HttpStatusCode::new(status.as_u16())
                .unwrap_or_else(|_| HttpStatusCode::new(500).unwrap_or_else(|_| unreachable!()));
            return Err(TransportError::ProviderRejected { status: code, body });
        }

        let parsed: VonageSmsResponse = resp.json().await?;
        let provider_message_id = ProviderMessageId::parse(&parsed.message_uuid)?;
        info!(
            message_uuid = %provider_message_id,
            to = %msg.to,
            "sent SMS via Vonage Messages API"
        );
        Ok(MessageReceipt {
            provider_message_id,
        })
    }
}

/// Inbound SMS webhook payload delivered by the Vonage Messages API v1.
#[derive(Debug, Clone, Deserialize)]
pub struct VonageInboundWebhook {
    pub message_uuid: String,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub message_type: Option<String>,
}

/// Delivery status webhook payload delivered by the Vonage Messages API v1.
#[derive(Debug, Clone, Deserialize)]
pub struct VonageStatusWebhook {
    pub message_uuid: String,
    pub status: String,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub timestamp: Option<String>,
}

#[derive(Deserialize)]
struct VonageJwtClaims {
    payload_hash: Option<String>,
}

/// Verifies a Vonage Messages API v1 webhook `Authorization: Bearer <jwt>` header
/// using HS256 (HMAC-SHA256 with the Vonage Signature Secret) and checks the
/// SHA-256 `payload_hash` claim against the raw request body.
pub fn verify_vonage_webhook_jwt(
    auth_header: &str,
    raw_body: &[u8],
    signature_secret: &str,
) -> Result<(), TransportError> {
    let token = auth_header
        .trim()
        .strip_prefix("Bearer ")
        .or_else(|| auth_header.trim().strip_prefix("bearer "))
        .ok_or_else(|| {
            TransportError::InvalidWebhookSignature("missing Bearer token".to_string())
        })?;

    let mut parts = token.split('.');
    let (Some(header_b64), Some(payload_b64), Some(sig_b64), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(TransportError::InvalidWebhookSignature(
            "malformed JWT structure".to_string(),
        ));
    };

    let signing_input = format!("{header_b64}.{payload_b64}");
    let provided_sig = URL_SAFE_NO_PAD
        .decode(sig_b64)
        .map_err(|_| TransportError::InvalidWebhookSignature("invalid base64 signature".into()))?;

    let mut mac = Hmac::<Sha256>::new_from_slice(signature_secret.as_bytes())
        .map_err(|_| TransportError::InvalidWebhookSignature("invalid signature secret".into()))?;
    mac.update(signing_input.as_bytes());
    mac.verify_slice(&provided_sig)
        .map_err(|_| TransportError::InvalidWebhookSignature("HS256 signature mismatch".into()))?;

    let claims_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| TransportError::InvalidWebhookSignature("invalid base64 claims".into()))?;
    let claims: VonageJwtClaims = serde_json::from_slice(&claims_bytes)
        .map_err(|_| TransportError::InvalidWebhookSignature("invalid JSON claims".into()))?;

    if let Some(expected_hash) = claims.payload_hash {
        let mut hasher = Sha256::new();
        hasher.update(raw_body);
        let actual_hash = format!("{:x}", hasher.finalize());
        if !actual_hash.eq_ignore_ascii_case(&expected_hash) {
            return Err(TransportError::InvalidWebhookSignature(
                "payload_hash mismatch".to_string(),
            ));
        }
    }

    Ok(())
}

/// Validated configuration for the Vonage Verify v2 2FA client (`POST /v2/verify`).
#[derive(Debug, Clone)]
pub struct VonageVerifyV2Config {
    pub base_url: EndpointUrl,
    pub brand: String,
    pub channel: VonageChannel,
    pub auth: VonageAuth,
    pub timeout: RequestTimeout,
}

/// Vonage Verify v2 API client (`POST /v2/verify` and `POST /v2/verify/{request_id}`).
#[derive(Debug, Clone)]
pub struct VonageVerifyV2Client {
    http: Client,
    config: VonageVerifyV2Config,
}

impl VonageVerifyV2Client {
    pub fn new(config: VonageVerifyV2Config) -> Result<Self, TransportError> {
        let http = Client::builder()
            .timeout(config.timeout.as_duration())
            .build()?;
        Ok(Self { http, config })
    }
}

#[derive(Serialize)]
struct VerifyV2StartRequest<'a> {
    brand: &'a str,
    workflow: [VerifyV2WorkflowStep<'a>; 1],
}

#[derive(Serialize)]
struct VerifyV2WorkflowStep<'a> {
    channel: &'static str,
    to: &'a str,
}

#[derive(Deserialize)]
struct VerifyV2StartResponse {
    request_id: String,
}

#[derive(Serialize)]
struct VerifyV2CheckRequest<'a> {
    code: &'a str,
}

#[async_trait]
impl TwoFactorVerifier for VonageVerifyV2Client {
    async fn start_verification(
        &self,
        to: &PhoneNumber,
    ) -> Result<VerifyRequestId, TransportError> {
        let url = self.config.base_url.join_path("/v2/verify");
        let payload = VerifyV2StartRequest {
            brand: &self.config.brand,
            workflow: [VerifyV2WorkflowStep {
                channel: self.config.channel.as_str(),
                to: to.as_str(),
            }],
        };

        let mut req = self.http.post(&url).json(&payload);
        req = match &self.config.auth {
            VonageAuth::BearerJwt(jwt) => req.bearer_auth(jwt),
            VonageAuth::Basic {
                api_key,
                api_secret,
            } => req.basic_auth(api_key, Some(api_secret)),
        };

        let resp = req.send().await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            let code = HttpStatusCode::new(status.as_u16())
                .unwrap_or_else(|_| HttpStatusCode::new(500).unwrap_or_else(|_| unreachable!()));
            return Err(TransportError::ProviderRejected { status: code, body });
        }

        let parsed: VerifyV2StartResponse = resp.json().await?;
        let request_id = VerifyRequestId::parse(&parsed.request_id)?;
        info!(
            request_id = %request_id,
            to = %to,
            "initiated 2FA workflow via Vonage Verify v2"
        );
        Ok(request_id)
    }

    async fn check_code(
        &self,
        request_id: &VerifyRequestId,
        code: &OtpCode,
    ) -> Result<bool, TransportError> {
        let path = format!("/v2/verify/{request_id}");
        let url = self.config.base_url.join_path(&path);
        let payload = VerifyV2CheckRequest {
            code: code.as_str(),
        };

        let mut req = self.http.post(&url).json(&payload);
        req = match &self.config.auth {
            VonageAuth::BearerJwt(jwt) => req.bearer_auth(jwt),
            VonageAuth::Basic {
                api_key,
                api_secret,
            } => req.basic_auth(api_key, Some(api_secret)),
        };

        let resp = req.send().await?;
        let status = resp.status();
        if status.is_success() {
            return Ok(true);
        }
        // Vonage Verify v2 returns 400/404/409/410 when code is wrong, expired, or exhausted.
        if matches!(status.as_u16(), 400 | 404 | 409 | 410) {
            return Ok(false);
        }
        let body = resp.text().await.unwrap_or_default();
        let http_code = HttpStatusCode::new(status.as_u16())
            .unwrap_or_else(|_| HttpStatusCode::new(500).unwrap_or_else(|_| unreachable!()));
        Err(TransportError::ProviderRejected {
            status: http_code,
            body,
        })
    }
}
