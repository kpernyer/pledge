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

> **For future agents:** Explains why Pledge introduced repaired v2 training (`model/data/train-v2`) and test (`model/data/test-v2`) datasets narrowed to conditional commitment feasibility alongside a server-side `AcceptanceEvidence` gate in `pledge-domain` / `pledge-server`, while holding synthetic expansion until Base `Qwen3.5-4B` is benchmarked on `test-v2`.

## Context & Precise Findings from v1

Auditing v1 (`D5` + `iteration-1` `f4a5c76f`) and reviewing the initial v2 build identified four concrete engineering requirements:

1. **Separating Acceptance Recognition from Conditional Feasibility:**
   - On `D5` (`189` rows), `59` pilot cases had been reclassified from risk bands to `out_of_scope`: `24` had genuine timing gaps (unanchored durations) and `35` lacked only verbal owner acceptance (plus `1` top-up planning card, `D5` row `167`). Base `Qwen3.5-4B` missed all `59` reclassified pilot cases and `62/102` `D5` clarification cases overall (`62` of its `80` total errors), while matching `69/87` (`79.3%`) on accepted commitments.
   - However, narrowing the model to conditional draft feasibility requires **server-side acceptance gating**: if `AppService` called a v2 model and entered `AwaitingConfirmation` directly, an unanswered request (Ravi, `D5` row `181`) or silent nod (Tom, `D5` row `183`) would be presented as a commitment forecast.
2. **Feature-Reduction Hypothesis & Target Normalization:**
   - Half of the v1 training rows (`150/300`) were conversational deferral replies, `77` `D5` user inputs contained `$` signs vs. `0` in v1 training, and `146` raw training pairs named `"Priya"`. Whether fewer features improve forecasting is an empirical **hypothesis** (since `v2` changes both the question and the features, Base Qwen and v2 adapters must be compared on the same repaired `test-v2` split; isolating pure feature removal requires comparing full vs. reduced versions of the same briefs with feasibility labels held fixed).
   - Always returning `recommended_adjustments: []` for `high` is an explicit **new v2 rule** (v1 required `[]` only when no adjustment was needed; `32` v1 `high` scenarios carried adjustments).
3. **Eliminating Cleaner Truncation, Wording Shortcuts, and Fixed-Date Leaks:**
   - Comma-delimited `Owner: X, Deliverable: Y, Deadline: Z.` rows (`test-v2` rows `121`, `129`, `131`) must bound `Owner:` removal at commas/field headers and pass an independent deliverable+timing preservation check.
   - Validation OOS rows (`8`) must be authored independently (omitted deadlines, concrete dates with vague deliverables, bare durations, casual wishes — zero meta-phrases like `"no target deadline assigned"`) so training n-grams cannot shortcut validation (`0/8` top-13 train OOS trigram recall on `valid-v2`).
   - Fixed/immovable/portal-cutoff adjustments (`33` repaired across train/valid) must pass an independent stem co-occurrence audit separate from the repair regex.

## Decision

1. **Server Acceptance Gate (`pledge-domain::AcceptanceEvidence`, `AppService`):**
   - `AppService::forecast_direct` (`POST /api/v1/forecast`) requires `AcceptanceEvidence::Confirmed`, returning `OutOfScope` clarification for unanswered requests, bare assignments, tentative hedges, or nods; `AppService::assess_draft_feasibility` (`POST /api/v1/draft-feasibility`) exposes conditional draft reads.
   - Over SMS, unconfirmed drafts stay in `SessionState::Clarifying` with a `"Draft feasibility (if accepted): ... — not yet a commitment"` reply, blocking premature `YES` tracking until explicit acceptance arrives (verified end-to-end on Ravi's unanswered request and Tom's nod).
2. **Repaired `v2.1` Datasets (`226` train, `24` valid, `184` test) — Hold 600-Row Expansion:**
   - Keep `v1` (`benchmark/v1/test.jsonl`, SHA-256 `2c7b1fe6...`) untouched.
   - Ship audited `test-v2` (`85554378...`), `train-v2` (`f7b8dcf3...`), and `valid-v2` (`ce97f8e2...`) with `0` `$` signs, `100%` in-scope promise/timing preservation, `0` independent fixed-date contradictions, and `0/8` validation trigram shortcut hits.
   - Establish the Base `Qwen3.5-4B` baseline on `test-v2` **before** running any synthetic expansion (`distil dataset generate-synthetic-data-train` / `distil slm create-from-dataset`).
   - **Completed Base `Qwen3.5-4B` 3-field JSON baselines on `test-v2`:**
     - `prompt-v1` (`85554378...`): `137/184` (`74.46%`) raw label, **`111/184` (`60.33%`) usable valid** (`26` schema failures on otherwise correct labels), `0/22` bare-duration recall, `0/123` false OOS, `21/29` (`72.41%`) fixed-date compliance (`8/8` flags manually confirmed as true violations).
     - Clarified array-of-strings prompt (`f5af33e6...`): **`135/184` (`73.37%`) usable valid** (**`184/184` = `100%` schema-valid**), `99/123` (`80.49%`) in-scope, `0/22` bare-duration recall, `0/123` false OOS, `23/29` (`79.31%`) fixed-date compliance (`6/6` flags manually confirmed).
3. **Jev-Like Label-Only Decision Experiment (`model/training/v2-label/`, Distil Dataset `a9f4ca60-6470-41c7-a4b7-a58a8689ebd0`):**
   - Derived exact fixed-split label-only copies (`226` train, `24` valid, `184` test; `base.task: question-answering`, single label target) and ran three head-to-head comparisons on the identical `184` briefs:
     - Base label-only Qwen scored 138/184, including 102/123 well-formed briefs and 0/22 bare durations. The four-block local adapter (`r=16`, `3.76M` params) scored 129/184, including 93/123 and 0/22.
     - Distil Cloud's 2-epoch `Qwen3.5-4B` run (`3eaebeec-2d27-485c-8bbc-51898baaa17d`, `$0.06` debited) adapted **all `32 / 32` language blocks at `r=64`, `lora_alpha=64` (`84.93M` trainable params)**. Under Distil's own cloud vLLM evaluator, exact match dropped from `133/184` (`72.28%` untuned) to `107/184` (`58.15%` tuned). It caught `22/22` bare durations (`59/61` clarifications overall), **at the cost of misclassifying `22/30` well-formed dated test briefs containing `Duration:` as `out_of_scope`** (`32/123` total needless clarifications; `48/123` correct risk bands; `0/43` `low -> high`), because `22/22` `Duration:`/`Estimated effort:` rows in the 226-row training set were `out_of_scope` (`0` in-scope training rows carried `Duration:`). Per the predeclared gate, the synthetic-training round is closed with untrained `Qwen3.5-4B` retained as incumbent. [Cloud run report](../../../model/training/v2-label/cloud-qwen3.5-4b/results.md)
     - Jev scored 153/184 with step-by-step instructions and 132/184 with Qwen’s verbatim definitions in its choice fields. Eevo scored 150 and 133 respectively. See the [combined scorecard and cloud run](../../../model/training/v2-label/results.md) and [[ADR-008 — Post-Training Path (SFT Distillation + LoRA) Before Deeper Rewiring]].

## 2026-11-29 review of the v2 baseline

Base Qwen assigned the correct label to **137/184** synthetic briefs. **111/184 (60.3%)** had both the correct label and valid three-field output. All 26 malformed responses had the right label. In 25 of them, the model returned the clarifying question as a string where the server expects an array. These counts use the original v2 prompt and frozen test hash `85554378…`. [Saved predictions](../../../model/training/v2/baseline/qwen3.5-4b/predictions.jsonl)

**Correction to the fixed-date figure above.** The scorer reported 92/100 across all schema-valid medium and low predictions. Only 29 triggered the fixed-date check. Of those, **21/29 (72.4%) passed** and eight were flagged for manual review. The other 71 had no matching rigidity cue. [Scorer](../../../model/training/v2/evaluate_v2.py) · [Fixed-date check](../../../model/training/v2/build_v2_datasets.py)

**Two implementation findings remain open.**

- **Owner acceptance.** The gate defaults to confirmed for “Can you send the quote by Friday?” and matches the word “accepted” in “Owner: Ravi has not accepted the task.” Add both as clarification cases and pair them with “I’ll send the quote by Friday” as a confirmed undertaking. Require positive evidence attributable to the owner. [Acceptance logic](../../../server/pledge-domain/src/acceptance.rs)
- **Evaluation resumption.** The evaluator checks the dataset hash when resuming. Reusing a completed base-model output directory for an adapter can silently reuse every base prediction. Give each run its own directory and verify the model revision, adapter digest, prompt and decoding settings before resuming. [Evaluator](../../../model/training/v2/evaluate_v2.py)

**Recommended next experiment.** Keep the 600-row expansion on hold. Specify that `recommended_adjustments` is always an array of strings, including for a single question. Score untrained Qwen with that prompt first. Then compare the 226-row training run with that new baseline using identical briefs, prompt and decoding settings. Report exact-label accuracy and correct-label-plus-valid-output separately.

The main behavioral target is the distinction between “Estimated effort: 12 weeks” and “Due 12 weeks from today.” The first needs a timing question. The second gives a dependable deadline for the feasibility assessment. Base Qwen caught **0/22** unanchored durations and sent **0/123** well-formed briefs for needless clarification. Track both counts together. [[Evaluation & Honest Comparison]] · [[2026-11-29]]

## Related

[[Pledge]] · [[ADR-005 — Commitment Evidence and Outcome Learning]] · [[ADR-006 — Pure-Rust TursoDB Memory and Conversational Voice Layer]] · [[Evaluation & Honest Comparison]] · [[index]] · [[2026-11-28]]
