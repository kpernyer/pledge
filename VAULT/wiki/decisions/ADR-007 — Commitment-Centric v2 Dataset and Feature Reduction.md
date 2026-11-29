---
type: decision
date: 2026-11-29
status: accepted
tags:
  - decision
  - dataset
  - acceptance-gate
  - distillation
ai-first: true
---

# ADR-007 — Commitment-Centric v2 Dataset and Feature Reduction

> **For future agents:** Records the current separation between deterministic server-side owner-acceptance gating (`AcceptanceEvidence`) and conditional commitment feasibility (`model/data/train-v2`, `model/data/test-v2`), plus the verified baseline and guardrail outcomes. Chronological iteration details live in [`../../../HISTORY.md`](../../../HISTORY.md).

## Decision

1. **Default-Closed Server Acceptance Gate (`pledge-domain::AcceptanceEvidence`, `AppService`):**
   - `AppService::forecast_direct` (`POST /api/v1/forecast`) requires positive, non-negated undertaking evidence (`AcceptanceEvidence::Confirmed`), returning `OutOfScope` clarification for bare assignments, unanswered request questions, silent nods, receipt-only acknowledgements (*"Yes, I received the request"*), tentative hedges (*"I'll try"*), and negated verbs (*"has not accepted"*).
   - `AppService::assess_draft_feasibility` (`POST /api/v1/draft-feasibility`) exposes conditional draft reads. Over SMS, unconfirmed drafts remain in `SessionState::Clarifying` until explicit acceptance is present.
2. **Repaired `v2.1` Feasibility Suite (`226` train, `24` valid, `184` test) & Run Fingerprinting:**
   - Keeps `v1` (`benchmark/v1/test.jsonl`, SHA-256 `2c7b1fe6...`) frozen and adds de-identified 5-feature `v2` datasets (`test-v2` SHA-256 `85554378...`, `train-v2` `f7b8dcf3...`, `valid-v2` `ce97f8e2...`) verified for `100%` promise/timing preservation, `0` fixed-deadline contradictions, and `0/8` validation n-gram shortcuts.
   - Evaluators (`evaluate_v2.py`, `run_benchmark.py`) record and verify `run_manifest.json` fingerprints (dataset hash, model/adapter identity, prompt hash, decoding settings) before resuming saved predictions.
3. **Prompt Clarity + Deterministic Fixed-Date Guardrail Over Synthetic Expansion:**
   - Clarifying that `recommended_adjustments` is always an array of strings lifted Base `Qwen3.5-4B` on `test-v2` from `111/184` (`60.3%`) to **`135/184` (`73.4%`) valid+correct** (`184/184` valid JSON).
   - `Forecast::enforce_fixed_deadline_constraints` deterministically removes date-moving suggestions on rigid/regulatory/portal cutoffs (`29/29` compliance on applicable `test-v2` predictions).
   - Synthetic 600-row expansion remains closed following the `v2-label` SFT evaluation in [[ADR-008 — Post-Training Path (SFT Distillation + LoRA) Before Deeper Rewiring]].

## Related
- [[Pledge]] · [[Evaluation & Honest Comparison]]
- [[ADR-005 — Commitment Evidence and Outcome Learning]]
- [[ADR-008 — Post-Training Path (SFT Distillation + LoRA) Before Deeper Rewiring]]
- [[ADR-011 — Sequence-Preserving TursoDB Schema for Two-Job Learning and Proactive Org Briefs]]
