---
type: critical-facts
date: 2026-11-29
tags:
  - meta
ai-first: true
---

# Critical Facts

- **Project:** Pledge — self-hosted Rust commitment forecasting, multi-threaded SMS/WhatsApp collaboration, and sequence-preserving outcome learning.
- **Stack:** Rust 2024 Cargo workspace (`pledge-domain`, `pledge-inference`, `pledge-transport`, `pledge-store`, `pledge-server`), Axum 0.8, pure-Rust `TursoDB` (`turso 0.9`, 9 normalized tables in `server/data/pledge.db`), `proptest` (`74` passing tests).
- **Models & Routing:** Local unadapted `Qwen3.5-4B` (`mlx_lm.server`, `llama-server`, Ollama, vLLM) + deterministic Rust guardrails (`AcceptanceEvidence`, `Forecast::enforce_fixed_deadline_constraints`) for private forecasting (`PLEDGE_OFFLINE=true` runs 100% offline); optional online `Jev` (`--sms-jev`), `gemini-decision-1` intent routing, `Gemini 4` phrasing, and `Tavily` side-effect-free web lookup.
- **Messaging, Security & Outreach:** Vonage Messages API v1 (`sms` & `whatsapp` sandbox) + Vonage Verify v2 / OTP 2FA (`OtpCode`, `VerificationWindow`, `OtpAttemptBudget`), HS256 JWT + SHA-256 `payload_hash` webhook verification, `message_uuid` idempotency, `STOP`/`START` compliance, personalised Morning Briefs (`BRIEF`, `/morning-brief`), and due-soon reminders (`ON TRACK`, `EXTEND`, `/reminders`).
- **Two-Job Learning (`TursoDB` v2):** Separates `suggestion_feedback` (Job 1: conversation suggestions vs. user overrides) from `commitment_revisions` + immutable `commitments` (Job 2: `SupersededBeforeCommit`, `AbandonedDraft`, `SupersededByRenegotiation`, `Observable`, keeping unanswered `Open` items unknown).
- **Schema & Code Rules:** Exact 3-field `Forecast` JSON (`success_likelihood`, `primary_risks` <= 3, `recommended_adjustments`; no `decision` field); root `AGENTS.md` enforced. Chronological history lives in root [`HISTORY.md`](../HISTORY.md).
