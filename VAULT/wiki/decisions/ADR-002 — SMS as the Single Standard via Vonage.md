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

## Related
- [[Pledge]]
- [[ADR-001 — Server-Side Local 4B Model]]
- [[Workspace Overview]]
