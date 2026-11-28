---
type: decision
date: 2026-11-28
status: accepted
tags:
  - decision
  - storage
  - ux
  - vonage
ai-first: true
---

# ADR-006 — Pure-Rust TursoDB Memory and Conversational Voice Layer

> **For future agents:** Records the upgrade from flat JSON files to pure-Rust TursoDB (`turso`), the separation of locked 3-field forecast judgment from conversational SMS voice (`SmsComposer`), multi-topic session persistence, and live 2-way Vonage Sandbox + HTTP trace export.

## Decision
1. **Pure-Rust TursoDB Persistence (`TursoStore`):** Add `turso` (`0.9.0-pre.6`, pure-Rust SQLite-compatible engine, `fts` + `simd` features) to `pledge-store` as the default backend (`server/data/pledge.db`), with `sessions` and `commitments` tables indexed on `(owner_phone, is_closed, created_at DESC)`. Keep `JsonFileStore` for `.json` paths and pure in-memory unit/property tests.
2. **Judgment vs. Voice Separation (`SmsComposer`):** Keep `ModelClient` strictly locked to the 3-field JSON `Forecast` contract (`success_likelihood`, `primary_risks`, `recommended_adjustments`), while adding an `SmsComposer` voice layer (`OpenAiCompatClient` with split clarification vs. forecast prompts and `<think>` stripping, plus `DialogContext::compose_fallback()` when offline/mock) so SMS replies are natural, concise, and free of internal terminology.
3. **Smart Dialog Defaults & Multi-Topic Memory (`DialogContext` & `ParkedTopic`):**
   - Suggest concrete owners from recent ledger history (`you, <recent owner>, or someone else`), offer calendar-aware upcoming dates, and assume by default that "done" means the receiving party confirms OK.
   - Persist up to 5 parked live topics per phone (`Session.parked_topics`), acknowledge stale drafts (>10 min idle), and answer natural memory questions (*"What is cooking?"*, *"What commitments have I made recently"*) directly from TursoDB without polluting active drafts.
4. **Mini-Organisation Shared Memory & Continuous Learning:** Introduce `Organisation` (`OrgId`, `OrgName`) and `User` (`UserId`, `DisplayName`, uniquely identified by E.164 `PhoneNumber`) persisted in TursoDB (`organisations`, `users` tables). Teammates onboard via `CREATE <Org Name> | <Your Name>` / `JOIN <ORG-ID> <Your Name>` (or `/api/v1/orgs` admin API), share commitment history and teammate owner suggestions, can close org commitments from any member phone, and feed real closed outcomes into both future forecasts and anonymized `GET /api/v1/traces` exports for continuous model calibration.
5. **Vonage Authentication, Security & Reliability Best Practices:**
   - **E.164 identity & proof of possession:** Strict `PhoneNumber` normalization; inbound Vonage webhooks verify phone ownership on org join.
   - **Webhook JWT verification (`VONAGE_SIGNATURE_SECRET`):** Pure-Rust HS256 JWT + SHA-256 `payload_hash` verification over the raw request body (`verify_vonage_webhook_jwt`).
   - **Outbound auth:** Supports Vonage Application Bearer JWT and HTTP Basic (`VONAGE_API_KEY` / `VONAGE_API_SECRET`) over `rustls` TLS.
   - **Idempotency:** Deduplicates Vonage webhook retries by `message_uuid` in TursoDB (`processed_messages` table).
   - **Compliance & Sandbox UX:** `STOP` / `START` opt-out enforcement per user, `VonageChannel` (`sms` | `whatsapp` sandbox), and friendly greeting on Vonage Sandbox join phrases.

## Verification
- Verified end-to-end live 2-way multi-user loop across two real mobile devices (WhatsApp + WhatsApp Business) via Vonage Messages Sandbox (`VONAGE_CHANNEL=whatsapp`) + Tailscale Funnel + local `Qwen3.5-4B` (`mlx_lm.server`) + pure-Rust TursoDB (`pledge.db`): both users verified in a shared mini-organisation, mid-thread outcome closure (`DONE C-C419`), second-topic confirmation (`C-5B90`), and live anonymized trace export via `GET /api/v1/traces`.
- All 46 workspace tests (`pledge-domain`, `pledge-inference`, `pledge-server`, `pledge-store`, `pledge-transport`), `cargo fmt --check`, and `cargo clippy -- -D warnings` pass.

## Related
- [[Pledge]]
- [[ADR-002 — SMS as the Single Standard via Vonage]]
- [[ADR-004 — Forgiving Multi-Turn Dialog and Continuous Learning Loop]]
- [[ADR-005 — Commitment Evidence and Outcome Learning]]
