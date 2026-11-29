# Interaction Subsystem (`interaction/`)

Channel-agnostic messaging and phone-verification adapters connecting people to Pledge.

## Crate: `pledge-transport`

- **`Transport` trait:** Outbound message delivery (`OutboundMessage { to: PhoneNumber, body: SmsBody } -> Result<MessageReceipt, TransportError>`). Additional channels (Telegram, Signal) implement `Transport` without changing `server/` or `model/`.
- **`VonageMessagesClient` (`vonage.rs`):**
  - Sends outbound messages via **Vonage Messages API v1** (`/v1/messages`) across `VonageChannel::Sms` (`https://api.nexmo.com`) and `VonageChannel::Whatsapp` (`https://messages-sandbox.nexmo.com`).
  - Supports Application **Bearer JWT** and **HTTP Basic** (`VONAGE_API_KEY` + `VONAGE_API_SECRET`) over `rustls` TLS.
- **`VonageVerifyV2Client` & `TwoFactorVerifier` (`vonage.rs`):**
  - Triggers and verifies 6-digit phone ownership challenges via **Vonage Verify v2** (`POST /v2/verify` and `POST /v2/verify/{request_id}`), with automatic fallback to cryptographic 6-digit OTP delivery over `VonageMessagesClient` when Verify v2 is disabled or unavailable.
- **Webhook Authenticity (`verify_vonage_webhook_jwt`):**
  - Pure-Rust **HS256 JWT** signature check (`Authorization: Bearer <jwt>`) plus **SHA-256 `payload_hash`** verification over the raw webhook request body (`VONAGE_SIGNATURE_SECRET`).
- **`StdoutTransport`:** Local terminal simulator transport used by `pledge sim` and automated tests.

---

## Local Testing Shortcuts (No Vonage Credentials Required)

### 1. Interactive Terminal Simulator (`just sim` / `just sim-local` / `just sim-offline`)

```bash
just sim
# against a running local Qwen3.5-4B server (http://127.0.0.1:8080/v1):
just sim-local
# strictly offline (disables Gemini/Tavily/Jev cloud clients):
just sim-offline
```

### 2. Simulated Vonage Inbound Webhook (`pledge serve` + `curl`)

```bash
# Terminal 1
cargo run --bin pledge -- serve --bind 127.0.0.1:3001

# Terminal 2
curl -sS -X POST http://127.0.0.1:3001/webhooks/vonage/inbound \
  -H "Content-Type: application/json" \
  -d '{
    "message_uuid": "local-test-001",
    "from": "46701234567",
    "to": "46700000000",
    "channel": "sms",
    "message_type": "text",
    "text": "Email the external vendor quote to Acme"
  }' | jq .
```
