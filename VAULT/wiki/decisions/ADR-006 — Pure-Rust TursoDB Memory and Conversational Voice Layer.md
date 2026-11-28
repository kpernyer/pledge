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
4. **Vonage Channel Support & Live Trace Export:** Add typed `VonageChannel` (`sms` | `whatsapp`) for zero-cost 2-way Vonage Messages Sandbox demos alongside production SMS, and expose `GET /api/v1/traces` on `pledge-server` so anonymized learning traces can be exported live while the server holds the TursoDB file lock.

## Verification
- Verified end-to-end live 2-way loop on mobile via Vonage Messages Sandbox (`VONAGE_CHANNEL=whatsapp`) + Tailscale Funnel + local `Qwen3.5-4B` (`mlx_lm.server`) + pure-Rust TursoDB (`pledge.db`), including mid-thread outcome closure (`DONE C-C419`), second-topic confirmation (`C-5B90`), and live anonymized trace export via `GET /api/v1/traces`.
- All 42 workspace tests (`pledge-domain`, `pledge-inference`, `pledge-server`, `pledge-store`, `pledge-transport`), `cargo fmt --check`, and `cargo clippy -- -D warnings` pass.

## Related
- [[Pledge]]
- [[ADR-002 — SMS as the Single Standard via Vonage]]
- [[ADR-004 — Forgiving Multi-Turn Dialog and Continuous Learning Loop]]
- [[ADR-005 — Commitment Evidence and Outcome Learning]]
