use async_trait::async_trait;
use pledge_domain::{EndpointUrl, HttpStatusCode, ProviderMessageId, RequestTimeout, SmsSender};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::{MessageReceipt, OutboundMessage, Transport, TransportError};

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
