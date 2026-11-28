use async_trait::async_trait;
use pledge_domain::ProviderMessageId;
use uuid::Uuid;

use crate::{MessageReceipt, OutboundMessage, Transport, TransportError};

/// Local development / CLI simulator transport that logs replies instead of hitting Vonage.
#[derive(Debug, Default, Clone)]
pub struct StdoutTransport;

#[async_trait]
impl Transport for StdoutTransport {
    fn transport_name(&self) -> &'static str {
        "stdout-sim"
    }

    async fn send(&self, msg: OutboundMessage) -> Result<MessageReceipt, TransportError> {
        tracing::info!(to = %msg.to, body = %msg.body, "simulated outbound SMS");
        let id = ProviderMessageId::parse(&format!("sim-{}", Uuid::new_v4()))?;
        Ok(MessageReceipt {
            provider_message_id: id,
        })
    }
}
