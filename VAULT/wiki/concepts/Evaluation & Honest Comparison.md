---
type: concept
date: 2026-11-29
tags:
  - evaluation
  - benchmarks
  - lessons-learned
ai-first: true
---

# Evaluation & Honest Comparison

> **For future agents:** Synthesizes Pledge's completed benchmark results across the frozen 189-row `D5` suite and the repaired 184-row `v2` / `v2-label` suite, along with the engineering lessons that shaped the live system. Full chronological history is in [`../../../HISTORY.md`](../../../HISTORY.md) and [`../../../model/eval/EVALUATION.md`](../../../model/eval/EVALUATION.md).

## 1. Frozen `D5` Benchmark (`189` Rows — Combined Acceptance + Feasibility)

Evaluated with `0` errors across 10 configurations (`34 high`, `23 medium`, `30 low`, `102 out_of_scope`):

- **`B0` Heuristic rules:** `33.3%` overall (`41.4%` in-scope, `26.5%` OOS recall), `<1ms`, `$0`
- **`B1` Untrained `Qwen/Qwen3.5-4B`:** `57.7%` overall (`79.3%` in-scope, `39.2%` OOS recall), `100%` 3-field JSON, `0/30` `low -> high`, `$0` local
- **`S1` `Qwen3.5-4B` local 1-block MLX LoRA:** `56.6%` overall (`78.2%` in-scope, `38.2%` OOS recall), `96.8%` JSON
- **`S2` `Qwen3.5-4B` Distil Cloud 32-block LoRA (`61369a9e`):** `59.8%` overall (`81.6%` in-scope, `41.2%` OOS recall), `96.8%` JSON, `0/30` `low -> high`
- **`B2a` `gemini-3.1-pro-preview`:** `56.6%` overall (`74.7%` in-scope, `41.2%` OOS recall), `100%` JSON, `8.1s` median, `~$3.17/1k`
- **`B2b` `gemini-4-neon`:** `61.4%` overall (`85.1%` in-scope, `41.2%` OOS recall), `100%` JSON, `8.9s` median, `~$17.27/1k`
- **`B2c` `gemini-decision-1` (`0` output tokens):** `68.3%` overall (`48.3%` in-scope, `85.3%` OOS recall), `310ms` median, `~$0.047/1k`
- **`B3` [[Jev]] (`jev-1.14.0`, `0` output tokens):** `76.2%` overall (`51.7%` in-scope, `97.1%` OOS recall), `197ms` median, `~$0.37/1k`
- **`B4a` [[Eevo]] (`eevo-1.4` SystemOne):** `74.1%` overall (`48.3%` in-scope, `96.1%` OOS recall), `258ms` median, `~$0.024/1k`
- **`B4b` [[Eevo]] (`eevo-1.4` Consequence):** `70.4%` overall (`52.9%` in-scope, `85.3%` OOS recall), `277ms` median, `~$0.041/1k`

**Takeaway:** Decision models lead on fast ambiguity/acceptance detection (`85–97%` recall in `200–310ms`), while generative models lead on in-scope feasibility bands (`74.7–85.1%`) and produce the risks and adjustments required for SMS replies.

## 2. Repaired `v2` & `v2-label` Benchmarks (`184` Rows — Conditional Feasibility)

With owner acceptance moved into deterministic Rust (`AcceptanceEvidence::evaluate`, tested across bare requests, negations, acknowledgements, and tentative hedges), `test-v2` (`123` well-formed commitments, `61` missing deliverable or dependable timing, including `22` bare durations) tested three questions:

1. **Prompt clarity on 3-field JSON (`test-v2`):** Clarifying that `recommended_adjustments` is always an array of strings raised Base `Qwen3.5-4B` schema validity from `158/184` to `184/184` and valid+correct responses from `111/184` (`60.3%`) to `135/184` (`73.4%`). Deterministic `Forecast::enforce_fixed_deadline_constraints` resolved the remaining `6/29` fixed-date advice leaks.
2. **Controlled SFT on 4-way labels (`test-v2-label`):**
   - Base `Qwen3.5-4B` (local MLX): `138/184` (`102/123` bands, `0/22` bare durations, `0/123` false OOS).
   - Local 4-block MLX LoRA (`r=16`, `3.76M` params): `129/184` (`93/123` bands, `0/22` bare durations, `1/123` false OOS).
   - Distil Cloud 32-block LoRA (`r=64`, `84.93M` params, `3eaebeec`): `107/184` vs. `133/184` cloud untuned (`48/123` bands, `22/22` bare durations caught, `32/123` false OOS including `22/30` dated `Duration:` briefs). Because `22/22` `Duration:` rows in the 226 training examples were `out_of_scope` (`0` in-scope), full-depth SFT learned a surface lexical shortcut.
3. **Decision-API representation sensitivity:** On the same `184` briefs, [[Jev]] scored `153/184` (`22/22` bare durations) with a two-step question breakdown vs. `132/184` (`2/22`) with verbatim 4-way label text; [[Eevo]] scored `150/184` vs. `133/184`.

## 3. Resulting System Design
- Keep unadapted `Qwen3.5-4B` + deterministic Rust guardrails (`AcceptanceEvidence` + `enforce_fixed_deadline_constraints`) as the local forecaster (`ADR-008`).
- Pair optional `Jev` / `gemini-decision-1` front-door routing on online SMS profiles (`ADR-009`, `ADR-010`).
- Capture sequence-preserving, statistically censored real interaction and delivery data in `TursoDB` (`ADR-011`) rather than expanding synthetic SFT batches.

## Related
- [[Pledge]] · [[Distil Training for Laymen]] · [[Jev]] · [[Eevo]]
- [[ADR-007 — Commitment-Centric v2 Dataset and Feature Reduction]]
- [[ADR-008 — Post-Training Path (SFT Distillation + LoRA) Before Deeper Rewiring]]
- [[ADR-011 — Sequence-Preserving TursoDB Schema for Two-Job Learning and Proactive Org Briefs]]
