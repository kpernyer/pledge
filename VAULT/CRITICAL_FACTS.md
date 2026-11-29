---
type: critical-facts
date: 2026-11-28
tags:
  - meta
ai-first: true
---

# Critical Facts

- **Project:** Pledge — private, local-model commitment reality-check over SMS (Macathon hackathon project).
- **Stack:** Rust 2024 Cargo workspace (`pledge-domain`, `pledge-inference`, `pledge-transport`, `pledge-store`, `pledge-server`), Axum 0.8, pure-Rust TursoDB (`turso 0.9`, `server/data/pledge.db`), `proptest`.
- **Model & Voice:** Local `Qwen3.5-4B` (`model/training/scope.md`) served via OpenAI-compatible `/v1/chat/completions` (`mlx_lm.server`, `llama-server`, Ollama, vLLM) for private commitment forecasting (`PLEDGE_OFFLINE=true` runs 100% offline), paired on the live online SMS surface with Google `gemini-decision-1` (zero-output-token intent routing), `Gemini 4` (`FallbackChainComposer` + answer synthesis), and `Tavily` (`WorldKnowledgeClient` side-effect-free web lookup).
- **Messaging & Security:** Vonage Messages API v1 (`VonageChannel::Sms` | `VonageChannel::Whatsapp` sandbox) + Vonage 2FA (`VonageVerifyV2Client` `/v2/verify` + `VonageMessagesOtp` fallback, `OtpCode`, `VerificationWindow`, `OtpAttemptBudget`) behind `Transport` / `TwoFactorVerifier`, with E.164 phone identity, HS256 JWT + SHA-256 `payload_hash` webhook verification, `message_uuid` idempotency in TursoDB, and `STOP`/`START` compliance.
- **Mini-Organisation Memory:** Multi-user `Organisation` + phone-identified `User` sharing commitment history, teammate owner suggestions, multi-topic live drafts, and continuous learning via `GET /api/v1/traces`.
- **Schema Lock:** Exact 3-field JSON (`success_likelihood`, `primary_risks` <= 3, `recommended_adjustments`). No `decision` field.
- **Code Standards:** Root `AGENTS.md` — no stringly-typed semantics, no anonymous intervals, no untyped semantic numbers, mandatory negative + property tests.
