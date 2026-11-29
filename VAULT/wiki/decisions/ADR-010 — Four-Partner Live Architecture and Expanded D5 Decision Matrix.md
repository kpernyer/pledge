---
type: decision
date: 2026-11-29
tags:
  - architecture
  - security
  - evaluation
  - vonage
  - gemini
  - tavily
  - distil
ai-first: true
---

# ADR-010 — Four-Partner Live Architecture and Expanded D5 Decision Matrix

> **For future agents:** Separates Pledge's runtime into four strictly bounded partner layers—**Vonage 2FA + SMS** (identity & transport), **Distil-tuned local `Qwen3.5-4B`** (private offline-capable commitment forecasting), **Google `gemini-decision-1` + `Gemini 4`** (live SMS intent routing & conversational synthesis), and **Tavily** (side-effect-free open-world web grounding)—validated empirically on the expanded 10-model frozen `D5` benchmark.

## Context

1. **Identity boundary (`Vonage 2FA`):** CLI and API callers (`pledge org join` / `/api/v1/chat`) identify themselves by E.164 phone number. Without a two-factor OTP gate, an attacker knowing an `ORG-XXXX` code and a teammate's phone number could spoof identity and read sensitive internal delivery history.
2. **Zero-surprise SMS UX (`Tavily + Gemini`):** During real commitment negotiations (or live judge testing), users ask external factual or counterparty questions (*"Find information about IKEA"*, *"What is the capital of Botswana?"*). Previously, non-ledger questions fell into `Command::Proposal` and corrupted active commitment drafts.
3. **Empirical model role selection (`Gemini 4 Neon` & `Gemini Decision 1` on `D5`):** Evaluating Google's `gemini-4-neon` and `gemini-decision-1` across all 189 frozen `D5` rows (`0` errors) confirmed a clean structural split:
   - **Zero-output-token decision models** (`gemini-decision-1`: `68.3%` overall, `85.3%` OOS recall in `310ms` at `$0.047/1k`; `jev-1.14.0`: `76.2%` / `97.1%`; `eevo-1.4`: `70.4–74.1%` / `85.3–96.1%`) excel at fast gating/intent routing (`~200–310ms`), while scoring `48.3–52.9%` on in-scope likelihood bands with zero text advice.
   - **Generative models** (`gemini-4-neon`: `61.4%` overall, **`85.1%` in-scope**, `100%` JSON at `8.9s` & `$17.27/1k`; Distil-tuned `Qwen3.5-4B`: **`59.8%` overall, `81.6%` in-scope** at `$0/1k` local) lead decisively on Step 2 forecasting and 3-field SMS advice, while zero-shot generative models plateau at `39.2–41.2%` on Step 1 clarity recall.

## Decision

1. **Vonage 2FA Gate (`pledge-domain` + `pledge-transport` + `pledge-server`):**
   - Added validated `OtpCode` (6 ASCII digits, CSPRNG generation, constant-time byte verification), `VerifyRequestId`, `OtpAttemptBudget` (`1..=3`), and `VerificationWindow` (`expires_at > issued_at`, 5-minute TTL).
   - Added `TwoFactorVerifier` (`VonageVerifyV2Client` `/v2/verify` + fallback `VonageMessagesOtp` via `VonageMessagesClient` `/v1/messages`), `POST /api/v1/orgs/{org_id}/2fa/{start,verify}`, `Command::VerifyOtp`, and `403 Forbidden` access enforcement on unverified org/chat requests.
2. **Side-Effect-Free Open-World SMS Routing (`Tavily + Gemini 4 + Decision 1 + Local Qwen`):**
   - Added `SearchQuery` (`1..=400` chars) and `Command::AskWorld(SearchQuery)` plus live `GeminiDecisionClient` (`models/gemini-decision-1`) intent routing so external questions never mutate `SessionState`.
   - Added `LiveWorldKnowledgeClient` combining `TavilyClient` (`POST /search`), live `Gemini 4` (`GEMINI_LIVE_MODEL`), and local `Qwen3.5-4B` fallback—sending **zero** `TursoDB` commitment history to cloud APIs.
3. **Strict Offline Mode (`PLEDGE_OFFLINE=true` / `just sim-offline`):**
   - Disables all cloud adapters so commitment forecasting, multi-turn SMS sessions, and world-knowledge fallback run 100% locally on `Qwen3.5-4B` + pure-Rust `TursoDB` with no internet connection.

## Related
- [[Pledge]] · [[Evaluation & Honest Comparison]] · [[ADR-001 — Server-Side Local 4B Model]] · [[ADR-002 — SMS as the Single Standard via Vonage]] · [[ADR-009 — Models and Suggestions in SMS Iterations]] · [[index]] · [[2026-11-29]]
