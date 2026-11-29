---
type: concept
date: 2026-11-29
tags:
  - distillation
  - training
  - storytelling
  - layman-guide
ai-first: true
---

# Distil Training for Laymen

> **For future agents:** This guide explains how Pledge trained a local model using teacher examples. The final section shows what changed when we tried it on 184 workplace briefs.

## The teacher and the apprentice

Imagine teaching an apprentice to read a promise. “The quote takes two days to prepare” says how much work to expect. “I’ll send the quote by Friday” gives someone a date they can count on. A good apprentice knows when to ask for a deadline. Once the promise is clear, they can look at the workload, past deliveries and missing information to judge how likely it is to be kept.

Pledge uses a larger model to draft examples. We review and edit the answers. A smaller model, Qwen, can then practice on those examples and run on a Mac. Distil provided synthetic training material and a cloud training option. The 226-example experiment described here ran locally using MLX.

## How we taught and tested the apprentice

1. **Write the job description.** In Pledge the server checks whether someone accepted the undertaking. The v2 model reads the proposed work. It asks for clarification when the deliverable or dependable timing is missing. For a well-formed brief it predicts high, medium or low likelihood of delivering the original scope by the original deadline at the agreed quality.
2. **Give it practice examples.** Each of the 226 training briefs has a target answer. Learning to produce those answers is **supervised fine-tuning**, or SFT. The process of teaching a student to imitate a teacher model is called **distillation**. SFT can use examples written by people too. [Sequence-level distillation](https://arxiv.org/abs/1606.07947)
3. **Choose a checkpoint.** The student went through the shuffled training set three times. After each pass, it took a separate 24-brief practice quiz. We kept the checkpoint with the lowest validation loss, a measure of how much probability it gave the expected answer tokens.
4. **Compare on the same exam.** The original Qwen and the trained Qwen each answered the same 184 briefs with one label. This tells us whether the training changed agreement with the answer key. We’ve now studied those questions and mistakes. A fresh exam is needed to test whether the next improvement carries over.
5. **Check what happened in real life.** To learn whether a high forecast deserves confidence, record it when the promise is made. When the work is due, check what was delivered, when and at what quality. A teacher’s answer gives us a practice label. The observed delivery tells us whether the promise was kept. [[ADR-005 — Commitment Evidence and Outcome Learning]]

## How the Mac learned

A model processes text through a sequence of layers. **LoRA** leaves the original weights in place and adds a small set of adjustable weights to selected parts. Removing the adapter restores the original model. Attaching it can improve some judgments and worsen others. Full fine-tuning makes all the model weights available to change. [LoRA](https://arxiv.org/abs/2106.09685)

Qwen has 32 blocks. We saved the intermediate outputs of the first 28 once for all 250 training and validation briefs. Each training pass reused those outputs and updated the adapters in the last four blocks. This saved work on the Mac. We chose four as a practical experiment. The results do not tell us which layer understands a deadline.

Three of the four trained blocks use a running state as they read. The fourth uses attention over earlier tokens. The first training attempt used an inference-only shortcut with no way to pass a learning signal backwards. Switching the trainable blocks into MLX training mode allowed the updates to run. [Local trainer](../../../model/training/v2-label/train_local_label.py)

## Where SFT fits in post-training

Post-training adapts a pretrained model for a purpose. Two decisions matter. **What feedback teaches it?** SFT supplies a target answer. Direct preference optimization (DPO) supplies a preferred answer and a less-preferred one. Reinforcement learning rewards outputs and adjusts the model to earn higher rewards. A reward can give partial credit. Human preferences can also be used to train a reward model for reinforcement learning (RLHF). **Which weights can change?** LoRA and full fine-tuning answer that separate question. [DPO](https://arxiv.org/abs/2305.18290) · [Training with human feedback](https://arxiv.org/abs/2203.02155)

## What happened on our exam

**Writing a clearer instruction helped immediately.** Pledge asks for a risk band, a list of risks and a list of suggested adjustments. Qwen sometimes returned the clarifying question as a plain sentence where the software expected a list. Explicitly requesting a list gave us 184 readable responses, up from 158. Responses with both a readable structure and the right band rose from 111 to 135. Six of 29 applicable responses still gave advice that conflicted with a fixed date.

**Training changed how often Qwen chose the middle answer.** On the one-label exam, the original Qwen got 138 right. The trained version got 129. It chose medium 52 times, up from 30. That fixed six mistakes and introduced fifteen. Both versions missed all 22 cases where an effort estimate was the only timing information. This gives us a specific lesson to test using fresh pairs of otherwise identical briefs.

**How we asked mattered for Jev and Eevo too.** With the two-step instructions both caught all 22 bare durations. When we put Qwen’s exact label definitions into their choice fields, Jev caught two and Eevo caught zero. The score belongs to the model together with the instructions it received. [[Evaluation & Honest Comparison]]

## Related
- [[Pledge]]
- [[Evaluation & Honest Comparison]]
- [[ADR-001 — Server-Side Local 4B Model]]
- [[ADR-004 — Forgiving Multi-Turn Dialog and Continuous Learning Loop]]
- [[ADR-007 — Commitment-Centric v2 Dataset and Feature Reduction]]
- [[ADR-008 — Post-Training Path (SFT Distillation + LoRA) Before Deeper Rewiring]]
- [[index]]
- [[2026-11-29]]
