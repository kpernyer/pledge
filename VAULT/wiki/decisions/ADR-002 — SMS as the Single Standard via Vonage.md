---
type: decision
date: 2026-11-28
status: accepted
tags:
  - decision
  - transport
  - vonage
ai-first: true
---

# ADR-002 — SMS as the Single Standard via Vonage

> **For future agents:** Records why Pledge uses SMS and WhatsApp via the Vonage Messages API v1 (paired with Vonage Verify v2 / OTP 2FA) instead of a web dashboard, while keeping the Rust transport layer channel-agnostic.

## Decision
Use **SMS / WhatsApp** via the **Vonage Messages API v1** as the primary human interface, abstracted behind `pledge_transport::Transport` and `pledge_transport::TwoFactorVerifier`.

## Rationale
- Commitments happen away from project dashboards. Messaging is pre-installed on every phone with zero onboarding and built-in two-way push notifications for Morning Briefs and due-soon reminders.
- Short messaging naturally constrains replies to concise, actionable risk signals matching the locked 3-field `Forecast` schema.
- Replacing visual UI widgets with backend conversation state—multi-topic thread parking (`session_threads`), `<90s` vs. `>=90s` subject anchoring (`ThreadRecency`), 10-minute stale-draft guards, single-word `DraftOffer` overrides, and side-effect-free open-world detours—keeps interaction fast without losing precision (`DEMO/NO_UI_SIDEKICK.md`).
- Keeping delivery behind `Transport` allows Telegram or Signal adapters to plug in without changing `pledge-domain`, `pledge-inference`, or `pledge-store`.

## Related
- [[Pledge]]
- [[ADR-001 — Server-Side Local 4B Model]]
- [[ADR-010 — Four-Partner Live Architecture and Expanded D5 Decision Matrix]]
- [[ADR-011 — Sequence-Preserving TursoDB Schema for Two-Job Learning and Proactive Org Briefs]]
- [[Workspace Overview]]
