# Interaction System (`interaction/`)

Everything responsible for how humans converse with Pledge.

- `pledge-transport/` — Channel-agnostic `Transport` trait, **Vonage Messages API v1 (SMS)** client + inbound/status webhook structs, and `StdoutTransport` for local terminal simulation.
- Future adapters (Telegram, Signal, WhatsApp) implement `Transport` here without touching `server/` or `model/`.

---

## Local SMS Shortcuts (No Vonage Account Needed)

### Shortcut 1 — Interactive Terminal SMS (`pledge sim`)

Runs the full forgiving multi-turn SMS session + commitment ledger locally in your terminal:

```bash
cargo run --bin pledge -- sim --from +46701234567
```

To point the same terminal SMS simulator at your **local 4B model** instead of the offline mock:

```bash
cargo run --bin pledge -- \
  --model-backend openai-compat \
  --model-url http://127.0.0.1:8080/v1 \
  --model-name qwen3.5-4b-commitment \
  sim --from +46701234567
```

### Shortcut 2 — Simulated Vonage HTTP Webhook (`pledge serve` + `curl`)

Exercises the exact Axum `/webhooks/vonage/inbound` JSON path locally (with outbound SMS printed to stdout when `VONAGE_FROM_NUMBER` is unset):

```bash
# Terminal 1: start the webhook server
cargo run --bin pledge -- serve

# Terminal 2: send a simulated Vonage inbound SMS webhook
curl -sS -X POST http://127.0.0.1:3000/webhooks/vonage/inbound \
  -H "Content-Type: application/json" \
  -d '{
    "message_uuid": "local-test-001",
    "from": "46701234567",
    "to": "46700000000",
    "channel": "sms",
    "message_type": "text",
    "text": "Send the Acme quote"
  }' | jq .
```
