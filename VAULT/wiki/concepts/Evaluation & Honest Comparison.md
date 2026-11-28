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
- **B3 `[[Jev]]` (`jev-1.14.0`):** **76.2% acc** (51.7% in-scope, **97.1% OOS rec / 85.0% F1**), 197ms, ~$0.37/1k (prob only)
- **B4a `[[Eevo]]` (`eevo-1.4` SystemOne):** 74.1% acc (48.3% in-scope, 96.1% OOS rec / 84.8% F1), 258ms, ~$0.024/1k (prob only)
- **B4b `[[Eevo]]` (`eevo-1.4` Consequence):** 70.4% acc (52.9% in-scope, 85.3% OOS rec / 82.1% F1), 277ms, ~$0.041/1k (prob only)

**Core Takeaway:** Zero-shot LLMs (`Qwen3.5-4B` & `gemini-3.1-pro-preview`) dominate Step 2 likelihood forecasting (75–79%), while decision models (`Jev` & `Eevo`) dominate Step 1 owner-acceptance detection (85–97% OOS recall). Post-training `Qwen3.5-4B` to close Step 1 while keeping Step 2 intact is a clear, measurable win.

## Local 1-Layer MLX LoRA vs. Full-Depth Distil Cloud LoRA
- **Local MLX LoRA** (`model/training/iteration-1/train_local.py`): adapts only the **final 1 of 32 layers** (`num_layers: 1`, `rank: 16`, `scale: 4.0`, 3.7 MB adapter) with layers 0–30 frozen & cached for fast, memory-safe Apple Silicon execution. Acts as a conservative lower bound.
- **Distil Cloud LoRA** (`model/training/iteration-1/train.yaml`): full-depth LoRA across **all 32 layers** on cloud GPUs—much higher capacity to reshape deeper attention patterns for owner-acceptance vs. assignment.

## Data Scaling Reality
- **300 synthetic rows (~$0.38):** Schema discipline + obvious risk signals.
- **1,000–2,000 synthetic rows (~$1.50–$3.00):** Counterfactual sensitivity (zero-history, simple email promises, fixed deadlines, quality rework).
- **200–500 real traces (`pledge export-traces`):** True calibration against observed outcomes (`DONE` / `LATE` / `MISSED`) — synthetic data alone cannot prove real-world predictive accuracy.

## Source & Related
- Full scorecard: `model/eval/EVALUATION.md`
- [[Pledge]]
- [[Jev]]
- [[Eevo]]
- [[ADR-001 — Server-Side Local 4B Model]]
- [[ADR-004 — Forgiving Multi-Turn Dialog and Continuous Learning Loop]]
