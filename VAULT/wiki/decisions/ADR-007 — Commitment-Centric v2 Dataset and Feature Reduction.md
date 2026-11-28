---
type: decision
date: 2026-11-28
status: accepted
tags:
  - decision
  - dataset
  - feature-engineering
  - distillation
ai-first: true
---

# ADR-007 — Commitment-Centric v2 Dataset and Feature Reduction

> **For future agents:** Explains why Pledge introduced parallel v2 training (`model/data/train-v2`) and test (`model/data/test-v2`) datasets narrowed strictly to commitment quality and feasibility rather than owner identity or conversational acceptance, while preserving v1 (`D5`) untouched for ongoing Distil Cloud comparison.

## Context & Problem Observed in v1

While the full 32-layer Distil Cloud LoRA job (`6d075f5f-c0d2-4d6d-82ae-453af71d2e07`) runs on v1 (`f4a5c76f` / `D5`), auditing the v1 data surfaced three structural reasons why a 4B student trained on 300 rows struggled to beat zero-shot baselines (`107/189` local LoRA vs. `109/189` base Qwen):

1. **Entangling Speech-Act Recognition with Feasibility Forecasting:**
   - `59` of `150` pilot cases were reclassified to `out_of_scope` solely because a planning card named an owner without quoting explicit acceptance, and `150` of `300` v1 training rows were conversational deferral replies (*"Let me check my board"*), leaving only `150` examples (`39 high`, `51 medium`, `60 low`) to teach actual delivery risk.
   - In Pledge's SMS server (`pledge-server` + [[ADR-005 — Commitment Evidence and Outcome Learning]]), owner attribution and confirmation belong at the deterministic session/dialog boundary (`OwnerName`, `ClarificationRound`), not inside risk-scoring model weights.
2. **Non-Causal Feature Bloat:**
   - v1 inputs carried personal names (`146` mentions of `"Priya"`), job titles, Slack/standup headers, raw dollar budgets (`$140K–$480K` in `79` test rows vs. `3` train rows), and headcount vanity counts that increase token variance without causal predictive signal.
3. **Target Supervision Inconsistencies in Raw Teacher Pairs:**
   - `32` of `45` `high` scenarios in `iteration-1` carried non-empty `recommended_adjustments` (contradicting the benchmark's `[]` rule), and `18` immovable-deadline scenarios suggested requesting deadline extensions.

## Decision

Keep v1 (`model/data/train`, `model/data/test`, `benchmark/v1/test.jsonl` SHA-256 `2c7b1fe6...`) frozen for apples-to-apples evaluation of the active Distil Cloud run, and introduce **parallel v2 datasets** (`model/data/train-v2` and `model/data/test-v2`, built deterministically by `model/training/v2/build_v2_datasets.py`) with:

1. **Commitment-Only `out_of_scope` Boundary:** Return `"out_of_scope"` **only** when the commitment itself lacks an observable deliverable or concrete rely-on timing (vague timing or unanchored duration without a start/target date). Never reject a clear deliverable + deadline over missing persona names or acceptance quotes.
2. **5-Signal De-Identified Feature Set:** Strip persona names, titles, chat headers, and raw `$` budgets, retaining only: (1) Deliverable & quality bar, (2) Timing & deadline rigidity, (3) Scope/buffer & capacity contention, (4) Prerequisites & external dependencies, and (5) De-identified track record (`0–5` outcomes).
3. **Strict Target Hygiene & Scaling Path:** Enforce `recommended_adjustments: []` on `high`, repair all immovable-deadline violations, hold out whole scenario families between `train-v2` (`226` rows) and `valid-v2` (`24` rows) with `0.0526` max 5-gram Jaccard against `test-v2` (`184` rows), and ship `model/training/v2/expand-train-600.yaml` to top up `train-v2` to `800+` commitment-only rows on Distil Cloud.

## Related

[[Pledge]] · [[ADR-005 — Commitment Evidence and Outcome Learning]] · [[Evaluation & Honest Comparison]] · [[index]] · [[2026-11-28]]
