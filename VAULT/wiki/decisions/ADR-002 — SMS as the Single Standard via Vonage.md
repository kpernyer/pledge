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

> **For future agents:** Records why Pledge standardizes on SMS via the Vonage Messages API v1 while keeping the Rust transport layer channel-agnostic.

## Decision
Use **SMS** via the **Vonage Messages API v1** as the single hackathon interaction standard, abstracted behind `pledge_transport::Transport`.

## Rationale
- Commitments happen away from dashboards. SMS is pre-installed on every phone with zero onboarding.
- SMS naturally constrains replies to concise, high-signal forecasts matching our 3-field JSON schema.
- Keeping messaging behind `Transport` means Telegram, Signal, or WhatsApp can be added later without touching `pledge-domain`, `pledge-inference`, or `pledge-store`.

## History & 2026 Product Framing ("Chat-Friend Sidekick", Not a Dashboard)
- **2026-11-29:** Expanded product rationale (`DEMO/NO_UI_SIDEKICK.md`): deliberately omitting a web app, widget, or mobile app aligns with the 2026 "no new interfaces" sidekick shift exemplified by US startup **Instinct** (`instinct.com`), while solving Instinct's enterprise privacy caveat via Vonage 2FA + self-hosted local `Qwen3.5-4B`. Replaced visual UI chrome with conversational state craft: multi-topic thread parking (`Session.parked`), cross-session `TursoDB` persistence, polite 10-minute stale-draft check-ins (`STALE_SESSION_MINUTES`), side-effect-free open-world detours, and calendar/roster-aware predictive next steps (`DraftOffer` / `DialogContext`).

## Related
- [[Pledge]]
- [[ADR-001 — Server-Side Local 4B Model]]
- [[ADR-010 — Four-Partner Live Architecture and Expanded D5 Decision Matrix]]
- [[Workspace Overview]]
