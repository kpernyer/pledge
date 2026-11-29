---
type: decision
date: 2026-11-29
status: accepted
tags:
  - decision
  - distillation
  - sft
  - lora
  - post-training
  - data-scaling
ai-first: true
---

# ADR-008 — Post-Training Path (SFT Distillation + LoRA) Before Deeper Rewiring

> **For future agents:** Use untrained Qwen as the reference for Pledge’s current feasibility task. This decision describes how to test an adapter and what evidence would justify keeping it.

## Decision

Use supervised fine-tuning (SFT) with teacher-derived examples and a removable LoRA adapter for controlled training experiments. Keep the untrained Qwen3.5-4B as the incumbent. Both the 226-row local 4-block adapter (`129/184`) and the `$0.06` Distil Cloud 32-block rank-64 adapter (`3eaebeec`, `107/184` vs `133/184` cloud untuned) missed the predeclared criteria; the synthetic-training round (`expand-train-600.yaml`) is closed in favor of collecting real commitment delivery outcomes. The product still returns the three-field forecast. The single-label task lets us measure the classification step separately.

## What the experiments established

Base and adapted Qwen received the same 184 briefs, instructions and decoding settings. Locally (`4/32` blocks, `r=16`, `3.76M` params), the adapter scored 129 against the base model’s 138: it corrected six medium cases, lost eleven high and four low cases, and missed all 22 bare durations (`0/123` needless clarifications on base, `1/123` on local LoRA). On Distil Cloud (`3eaebeec-2d27-485c-8bbc-51898baaa17d`, verified from `adapter_config.json` and `256` `.safetensors` headers to adapt **all `32/32` language blocks at `r=64`, `lora_alpha=64` = `84.93M` trainable params** for `2.0` epochs to `train_loss ~ 1e-5`), exact match dropped from `133/184` (cloud untuned) to `107/184` (cloud tuned): full-depth SFT caught `22/22` bare durations by memorizing a lexical `Duration:` -> `out_of_scope` shortcut (`22/22` `Duration:`/`Estimated effort:` rows in the 226 training examples were `out_of_scope` and `0` were in-scope), causing `22/30` well-formed dated test briefs containing `Duration:` to be falsely rejected (`32/123` total needless clarifications) and collapsing remaining `low`/`high` predictions into `medium` (`48/123` correct bands, `0/43` `low -> high`). LoRA let us restore the base behavior cleanly by keeping the adapter unloaded. [Cloud run report](../../../model/training/v2-label/cloud-qwen3.5-4b/results.md) · [[Evaluation & Honest Comparison]]

## Training choices

- **Targets and objective.** SFT learns from examples with target answers. A human can supply the target, or a teacher model can supply it for a student to imitate. Our data also include reviewed and programmatically edited answers. Training on teacher answers is one form of distillation. [Sequence-level knowledge distillation](https://arxiv.org/abs/1606.07947)
- **Preferences and rewards.** DPO trains directly on preferred and less-preferred answers. A common RLHF pipeline learns a reward model from human preferences and uses reinforcement learning to optimize a policy. Rewards can be graded or binary. Pledge currently has reference labels for SFT. A preference or reward experiment would need a suitable signal for the behavior under study. [DPO](https://arxiv.org/abs/2305.18290) · [InstructGPT](https://arxiv.org/abs/2203.02155)
- **Trainable parameters.** LoRA fits small weight updates at selected modules while preserving the underlying checkpoint. Full fine-tuning makes all weights eligible for updates. Adapter depth is a separate choice. The local experiment adapted the final four of 32 blocks. Performance depends on the task and training setup. [LoRA](https://arxiv.org/abs/2106.09685)

## Evidence for the next decision

1. On fresh validation briefs, pair an effort estimate with an otherwise identical brief giving a dependable deadline. Include valid briefs containing both. Measure missed clarifications, needless clarifications and correct risk bands separately.
2. If testing adapter depth, hold the data, base checkpoint, training schedule and scoring fixed. If testing class balance, hold the adapter setup fixed. Confirm any candidate gain on an untouched test set. A cloud quote alone establishes neither the effective layer coverage nor a gain.
3. For a claim about actual commitment success, record each forecast before delivery and link it to the original scope, date and quality outcome. Examine observed success rates in each predicted band and report uncertainty. Choose sample sizes according to the precision needed and the frequency of each outcome. [[ADR-005 — Commitment Evidence and Outcome Learning]]

## History

The initial November 29 decision proposed thousands of synthetic examples as a prerequisite for deeper training. The combined review retained the reversible SFT approach and replaced that estimate with measurable criteria for each experiment.

## Related
- [[Pledge]]
- [[Distil Training for Laymen]]
- [[Evaluation & Honest Comparison]]
- [[ADR-001 — Server-Side Local 4B Model]]
- [[ADR-005 — Commitment Evidence and Outcome Learning]]
- [[ADR-007 — Commitment-Centric v2 Dataset and Feature Reduction]]
- [[index]]
- [[2026-11-29]]
