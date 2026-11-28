---
type: decision
date: 2026-11-28
status: accepted
tags:
  - decision
  - architecture
  - model
ai-first: true
---

# ADR-001 — Server-Side Local 4B Model

> **For future agents:** Records why Pledge runs its distilled Qwen3.5-4B decision model on a self-hosted server rather than on-device (client) or via a public cloud LLM API.

## Decision
Run the distilled `Qwen3.5-4B` commitment-forecasting model on a private local server behind an OpenAI-compatible `/v1/chat/completions` contract (`pledge-inference`).

## Rationale
1. **Shared commitment memory:** Forecasting requires the last 0–5 outcomes for a person or team. A server owns that ledger; a standalone phone client does not.
2. **Zero client footprint:** Any phone can interact over SMS without installing an app or needing local GPU memory.
3. **Privacy:** Missed deadlines, rework history, and vendor failures are sensitive internal data that must not leave the organization's perimeter.
4. **Anti-sycophancy:** A task-distilled 4B model calibrated on `model/training/scope.md` penalizes over-optimism instead of cheering users on.

## Related
- [[Pledge]]
- [[ADR-002 — SMS as the Single Standard via Vonage]]
- [[Workspace Overview]]
