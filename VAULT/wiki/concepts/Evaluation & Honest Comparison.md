---
type: concept
date: 2026-11-28
tags:
  - evaluation
  - benchmarks
  - honesty
ai-first: true
---

# Evaluation & Honest Comparison

> **For future agents:** Defines the honest end-of-hackathon benchmark matrix comparing Pledge's distilled Qwen3.5-4B model against Heuristic, Zero-Shot 4B, Cloud Teacher LLM, [[Jev]] (decision model), and [[Eevo]] (consequence decision model), plus data scaling reality.

## Comparison Baselines
1. **B0 — Heuristic / Base-Rate** (`HeuristicMockClient` / historical on-time rate)
2. **B1 — Zero-Shot `Qwen3.5-4B`** (proves whether fine-tuning helped at all)
3. **S1 — Distilled `Qwen3.5-4B`** (Pledge's trained commitment-likelihood student)
4. **B2 — Teacher / Cloud LLM** (`zai.glm-5.3-low-thinking` or frontier LLM — measures quality ceiling vs. latency/cost/privacy tradeoff)
5. **B3 — [[Jev]]** (decision model — compares direct decision modeling vs. Pledge's decision-free 3-field forecast)
6. **B4 — [[Eevo]]** (consequence decision model — compares consequence-weighted decision modeling vs. Pledge's likelihood + adjustment forecast)

## Locked 189-Row Frozen `D5` Baseline (2026-11-28, prompt parity, 0 errors)
- **B0 `heuristic`:** 33.3% acc (41.4% in-scope, 26.5% OOS rec), 0ms, $0
- **B1 `Qwen/Qwen3.5-4B` (untrained):** **57.7% acc** (**79.3% in-scope**, 39.2% OOS rec), 100% 3-field JSON, 0/30 costly mistakes, $0 local
- **B2 `gemini-3.1-pro-preview`:** 56.6% acc (74.7% in-scope, 41.2% OOS rec), 100% 3-field JSON, 8.1s median, ~$3.17/1k
- **B2b `gemini-4-neon` (2026-11-29):** **61.4% acc** (**85.1% in-scope**, 41.2% OOS rec / 58.3% F1), 100% 3-field JSON, 0/30 costly mistakes, 8.9s median / 25.1s P95, ~$17.27/1k
- **B2c `gemini-decision-1` (2026-11-29):** 68.3% acc (48.3% in-scope, **85.3% OOS rec / 78.7% F1**), 0/30 costly mistakes, **310ms median**, **~$0.047/1k** (0 output tokens, prob only)
- **S2 `Qwen3.5-4B` Distil cloud run (`6d075f5f`):** **59.8% acc** (**81.6% in-scope**, 41.2% OOS rec), 96.8% JSON, 0/30 costly mistakes, $0 local-ready
- **B3 `[[Jev]]` (`jev-1.14.0`):** **76.2% acc** (51.7% in-scope, **97.1% OOS rec / 85.0% F1**), 197ms, ~$0.37/1k (prob only)
- **B4a `[[Eevo]]` (`eevo-1.4` SystemOne):** 74.1% acc (48.3% in-scope, 96.1% OOS rec / 84.8% F1), 258ms, ~$0.024/1k (prob only)
- **B4b `[[Eevo]]` (`eevo-1.4` Consequence):** 70.4% acc (52.9% in-scope, 85.3% OOS rec / 82.1% F1), 277ms, ~$0.041/1k (prob only)

On this v1 task the decision-model configurations caught more briefs needing clarification. Qwen scored a higher share of the well-formed briefs correctly. The v2 task moves owner acceptance to the server and uses a different test set. Keep comparisons within each version.

## Training scope and outcome data

The local v1 experiment adapted the final block. The local v2-label experiment adapted the final four. Check the effective adapter configuration for any cloud run before attributing a change to depth. Real-outcome calibration requires recording forecasts in advance and comparing each band with observed delivery. Sample-size needs depend on precision and the frequency of each outcome. [[ADR-005 — Commitment Evidence and Outcome Learning]]

## Source & Related
- Full scorecard: `model/eval/EVALUATION.md`
- [[Pledge]]
- [[Jev]]
- [[Eevo]]
- [[ADR-001 — Server-Side Local 4B Model]]
- [[ADR-004 — Forgiving Multi-Turn Dialog and Continuous Learning Loop]]

## November 29 paired v2 label experiment

The frozen comparison uses 184 synthetic workplace briefs with 123 well-formed commitments and 61 needing clarification. Its label answers measure agreement with the reviewed feasibility rubric. Testing actual delivery prediction requires forecasts recorded before the deadline and subsequent scope, timeliness and quality outcomes. See [[ADR-007 — Commitment-Centric v2 Dataset and Feature Reduction]] and [[2026-11-29]].

The same Jev and Eevo endpoints produced materially different results under two ways of presenting the rubric. With the earlier step-by-step native choice wording, Jev scored 153/184 and Eevo SystemOne 150/184. With the Qwen label definitions copied verbatim into the native criteria, they scored 132/184 and 133/184 respectively. Untrained label-only Qwen scored 138/184. Changing the wording and allocation of instructions between API fields changed the ordering. These runs each used one call per scored brief per configuration. Provider repeatability was not independently estimated.

The training comparison holds the Qwen checkpoint, prompt, decoding, inputs and scorer fixed. The 226 training briefs, 24 validation briefs and 184 test briefs have no exact duplicate inputs across splits. The predeclared training criteria and the subsequent exploratory check are in [the comparison protocol](../../../model/training/v2-label/comparison-protocol.md).

### Completed local training comparison

Qwen3.5-4B used rank-16 LoRA on the last four transformer blocks, 226 training briefs, three epochs and selection by loss on 24 validation briefs. Both Qwen runs used the same local checkpoint, greedy MLX decoding and 16-token limit. The API runs used Jev 1.14.0 and Eevo SystemOne 1.4 with the verbatim Qwen label definitions in their native choice fields.

| Model | Correct / 184 | Correct band / 123 | Clarifications caught / 61 | Bare durations caught / 22 | Unnecessary clarifications / 123 |
|---|---:|---:|---:|---:|---:|
| Base Qwen (local MLX) | 138 | 102 | 36 | 0 | 0 |
| Trained Qwen (local 4-block LoRA, `r=16`, `3.76M` params) | 129 | 93 | 36 | 0 | 1 |
| Trained Qwen (Distil Cloud 32-block LoRA, `r=64`, `84.93M` params, `3eaebeec`) | 107 | 48 | 59 | 22 | 32 |
| Jev | 132 | 93 | 39 | 2 | 0 |
| Eevo SystemOne | 133 | 96 | 37 | 0 | 0 |

Local 4-block training missed all three success criteria (`129/184`, `p = 0.078` on 21 discordant pairs vs. `138/184`). Distil Cloud's `$0.06` 2-epoch run (`3eaebeec-2d27-485c-8bbc-51898baaa17d`, verified from `adapter_config.json` and `256` `.safetensors` tensor headers to adapt all `32/32` language blocks at `r = 64`, `lora_alpha = 64` = `84,934,656` trainable parameters) dropped from `133/184` (`72.28%` untuned) to `107/184` (`58.15%` tuned) under Distil's own vLLM evaluator (`-31` vs. local base, two-sided McNemar `p = 0.0017`). Because `22/22` training examples containing a `Duration:` or `Estimated effort:` header were `out_of_scope` (`0` in-scope training rows carried `Duration:`), full-depth SFT memorized that lexical cue: it caught all `22/22` bare durations on test while misclassifying `22/30` well-formed dated test projects containing `Duration:` as `out_of_scope` (`32/123` total unnecessary clarifications) and shifting `20/43` `low` and `17/48` `high` cases to `medium` (`48/123` correct bands). All models returned valid labels on all 184 rows and recorded zero low-to-high errors on the 43 reference-low cases. Per the predeclared gate, the synthetic-training round is closed in favor of collecting real commitment delivery outcomes. [Cloud run report](../../../model/training/v2-label/cloud-qwen3.5-4b/results.md)

Both Qwen runs correctly banded 26/30 well-formed briefs with a literal `Duration:` field and sent zero of those 30 for clarification. Both missed all 22 bare durations. For the next diagnostic, pair otherwise identical validation briefs that say “Estimated effort is four weeks” and “Delivery is due four weeks from today.” Vary the wording and test the timing rule separately from banding well-formed briefs before expanding the dataset. The [row-level gains and losses](../../../model/training/v2-label/comparison-results.json) support rechecking the counts.

### Product takeaway and engineering review

Clarifying the JSON array instruction raised schema-valid answers from 158/184 to 184/184 and correct, well-formed answers from 111 to 135. Raw label agreement moved from 137 to 135. The clarified JSON and label-only versions chose different labels on 26 briefs, despite a difference of just three in their totals. Advice passed the fixed-date check on 21/29 applicable original-prompt responses and 23/29 with the clarified prompt. Format, label agreement and safe advice answer different product questions. The [combined scorecard](../../../model/training/v2-label/results.md) includes both API prompt variants and an exploratory Jev-then-Qwen replay.

The server rejects the tested unanswered request and negated acceptance examples. Two additional direct probes returned confirmed for “Yes, I received the request” and “I’ll try to send it by Friday.” Keep acknowledgement and tentative intent in the acceptance test plan. This issue sits upstream of the v2 feasibility benchmark. The evaluators also fingerprint each run before resuming saved predictions. [[ADR-008 — Post-Training Path (SFT Distillation + LoRA) Before Deeper Rewiring]]
