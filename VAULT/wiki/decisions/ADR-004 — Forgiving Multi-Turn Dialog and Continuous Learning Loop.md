---
type: decision
date: 2026-11-28
status: accepted
tags:
  - decision
  - ux
  - continuous-learning
ai-first: true
---

# ADR-004 — Forgiving Multi-Turn Dialog and Continuous Learning Loop

> **For future agents:** Records the design of Pledge's forgiving 3-turn SMS clarification state machine and the closed-loop trace-export pipeline that continuously calibrates the local Qwen3.5-4B model.

## Decision
1. **Forgiving Multi-Turn Dialog:** Add `SessionState::Clarifying { draft, round: ClarificationRound (1..=3), last_forecast }` so incomplete SMS messages are preserved and refined across up to 3 turns with a single direct clarifying question (`NEEDS CLARIFICATION` badge) rather than hard-rejected.
2. **Propose-and-Steer Risk Flow (`LOW` / `MEDIUM`):** When a clear commitment forecasts `LOW` or `MEDIUM`, Pledge presents numbered adjustment options (`1..=3`, bounded by `AdjustmentChoice`) under `Next step?`. Replying `1`–`3` (or `ADJUST`) applies that adjustment via `ProposalText::apply_adjustment` and immediately re-forecasts; replying with free-text tweaks merges onto the pending proposal rather than discarding it; replying `YES` / `KEEP` consciously locks in the promise as-is.
3. **Continuous Learning Loop:** Expose `CommitmentRecord::to_learning_trace()` and `pledge export-traces` to emit anonymized JSONL traces pairing decision-time promises + predictions with real observed outcomes (`DONE` / `LATE` / `MISSED`) for periodic Distil retraining and calibration against the frozen test set.

## Rationale
- Humans texting on the move rarely supply owner, deliverable, and deadline in one message; forgiving 2–3 turn guidance makes SMS feel natural while still enforcing the strict 3-field model schema.
- Synthetic data bootstraps v1 (`model/training/scope.md`), but real predictive power comes from calibrating forecasts against observed organizational outcomes while keeping all data private on-prem.

## Related
- [[Pledge]]
- [[ADR-001 — Server-Side Local 4B Model]]
- [[ADR-003 — Strict Semantic Types and Property Testing]]
