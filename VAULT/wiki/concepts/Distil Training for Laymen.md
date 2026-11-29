---
type: concept
date: 2026-11-29
tags:
  - distillation
  - training
  - lora
  - lessons-learned
ai-first: true
---

# Distil Training for Laymen

> **For future agents:** Plain-English explanation of teacher-student distillation, local Apple Silicon `MLX` LoRA vs. full-depth Distil Cloud LoRA, and what our controlled experiments on `Qwen3.5-4B` taught us about synthetic shortcuts and real outcome learning.

## 1. Overview: Estimate vs. Undertaking

*"The quote takes two days to prepare"* describes expected effort, not when anyone can count on delivery. *"I'll send the quote by Friday"* is a dated undertaking.

To test whether a compact **4B** model (`Qwen3.5-4B`) running privately on local hardware could learn sharper commitment judgment from a larger teacher model, we used **supervised fine-tuning (SFT)** with **LoRA** adapters—both locally on Apple Silicon (`MLX`) and on cloud GPUs (`Distil Labs`)—and checked every candidate against frozen held-out benchmarks before touching production weights.

## 2. Deep-Dive: How the Training & Evaluation Loop Works

1. **Task split (`ADR-007`):** Deterministic Rust (`AcceptanceEvidence`) verifies that an owner actually accepted the work. The model reads the proposed work and recent history: it asks for clarification when the deliverable or dependable date is missing, and otherwise predicts `high`, `medium`, or `low` delivery likelihood with grounded risks and adjustments.
2. **Removable LoRA adapters:** Instead of overwriting all 4 billion base parameters, LoRA attaches small low-rank update matrices (`r=16` locally on the final `1` or `4` of `32` blocks with cached prefix activations; `r=64` across all `32/32` blocks = `84.93M` trainable parameters on Distil Cloud). Detaching the adapter restores the exact base model. [LoRA](https://arxiv.org/abs/2106.09685) · [Sequence-level distillation](https://arxiv.org/abs/1606.07947)
3. **Apple Silicon `MLX` nuance:** Three of every four blocks in `Qwen3.5-4B` use recurrent DeltaNet state while the fourth uses full attention. Caching frozen prefix activations and switching trainable DeltaNet blocks out of inference-only fast paths into differentiable training mode enabled fast local experiments (`train_local_label.py`).

## 3. Lessons Learned From the Benchmarks

1. **Prompt specification solved formatting without training:** Explicitly stating that `recommended_adjustments` is always a JSON array of strings raised schema-valid responses on `test-v2` (`184` briefs) from `158/184` to `184/184`, and valid+correct responses from `111` to `135`.
2. **Full-depth SFT exposed an unbalanced cue in synthetic data:** In our `226` training briefs, all `22` examples containing a `Duration:` or `Estimated effort:` field needed clarification (`0` were dated in-scope commitments). Local 4-block LoRA (`129/184` vs. `138/184` base) missed all `22` bare durations on test. Distil Cloud's 32-block rank-64 LoRA (`3eaebeec`, `107/184` vs. `133/184` cloud untuned) caught all `22/22` bare durations—by learning `"if you see Duration:, ask a question"`, which also falsely rejected `22/30` valid dated test projects containing `Duration:`.
3. **Why real outcomes beat more synthetic rows (`ADR-011`):** A synthetic teacher can grade rubric consistency, not whether Monday's quote actually went out on Monday. Because our evaluation gate caught the shortcut, we kept unadapted `Qwen3.5-4B` + deterministic guardrails in the live server and structured `TursoDB` to capture real, sequence-censored commitment outcomes (`suggestion_feedback` + `commitment_revisions`).

## Related
- [[Pledge]] · [[Evaluation & Honest Comparison]]
- [[ADR-007 — Commitment-Centric v2 Dataset and Feature Reduction]]
- [[ADR-008 — Post-Training Path (SFT Distillation + LoRA) Before Deeper Rewiring]]
- [[ADR-011 — Sequence-Preserving TursoDB Schema for Two-Job Learning and Proactive Org Briefs]]
