# Honest Model Evaluation & Comparison Scorecard

> *"The pilot uses synthetic judgments. To test predictive value later, compare forecasts with observed outcomes on later commitments, including a baseline such as the on-time, accepted delivery rate for similar past work."* — [`model/training/scope.md`](../training/scope.md)

All models are evaluated on the **exact same frozen 189-row benchmark `D5`** (`model/data/test/test.jsonl`, symlinked to `model/training/benchmark/v1/test.jsonl`, SHA-256 `2c7b1fe6...`: **34 `high`, 23 `medium`, 30 `low`, 102 `out_of_scope`**) with **prompt parity** on the 2-step commitment definition (Step 1: explicit owner acceptance + observable deliverable + rely-on timing; Step 2: likelihood as written).

---

## 1. Locked 189-Row Frozen `D5` Baseline Leaderboard (2026-11-28 / 2026-11-29)

Raw per-row predictions and confusion matrices saved locally in `model/eval/results/baseline-d5-189rows.json` and `model/eval/results/gemini-4-and-decision-d5-189rows.json` (`0` errors across all `1,512` API/local evaluations).

| Backend | 4-Class Acc | In-Scope Acc (87 rows) | OOS Rec / F1 (102 rows) | Costly (`low → high`) | 3-Field JSON | Median / P95 ms | Est. $/1k | Privacy |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| **B0: `heuristic`** | 33.3% | 41.4% | 26.5% / 41.5% | 0.0% (0/30) | 100% | 0 / 0 ms | $0.000 | Local |
| **B1: `Qwen/Qwen3.5-4B` (Untrained)** | **57.7%** | **79.3%** | 39.2% / 55.9% | 0.0% (0/30) | **100%** | local | **$0.000** | **Local** |
| **B2a: `gemini-3.1-pro-preview`** | 56.6% | 74.7% | 41.2% / 57.9% | 0.0% (0/30) | **100%** | 8,116 / 11,207 ms | $3.168 | Cloud |
| **B2b: `gemini-4-neon` (Frontier Gen)** | **61.4%** | **85.1%** | 41.2% / 58.3% | 0.0% (0/30) | **100%** | 8,934 / 25,118 ms | $17.274 | Cloud |
| **B2c: `gemini-decision-1` (Decisions API)** | 68.3% | 48.3% | **85.3% / 78.7%** | 0.0% (0/30) | N/A (prob) | **310 / 568 ms** | **$0.047** | Cloud |
| **B3: `jev-1.14.0` (Decision)** | **76.2%** | 51.7% | **97.1% / 85.0%** | 0.0% (0/30) | N/A (prob) | **197 / 223 ms** | $0.373 | Cloud |
| **B4a: `eevo-1.4` SystemOne** | 74.1% | 48.3% | 96.1% / 84.8% | 0.0% (0/30) | N/A (prob) | 258 / 561 ms | **$0.024** | Cloud |
| **B4b: `eevo-1.4` Consequence** | 70.4% | 52.9% | 85.3% / 82.1% | 0.0% (0/30) | N/A (prob) | 277 / 413 ms | **$0.041** | Cloud |
| **S1: `Qwen3.5-4B`, first local LoRA** | 56.6% | 78.2% | 38.2% / 54.9% | 0.0% (0/30) | 96.8% | local | **$0.000** | **Local** |
| **S2: `Qwen3.5-4B`, Distil cloud run** | **59.8%** | **81.6%** | 41.2% / 57.9% | 0.0% (0/30) | 96.8% | local-ready | **$0.000** | **Local-ready** |

The cloud run trained on the original 300 examples and matched 113 of 189 frozen D5 labels. It correctly flagged 42 of 102 cases needing clarification. These counts provide a baseline for testing a reduced feature set on the same cases. [Per-case comparison](../training/iteration-1/evaluation/row-comparison.jsonl) · [Confusion matrix](../training/iteration-1/evaluation/comparison.json)

The first adapter matched 107 of 189 labels. The base model matched 109. The adapter recognized 39 of 102 cases requiring clarification and produced six malformed JSON answers. Keep the base model as the local reference. [First training results](../training/iteration-1/local-eval/results.md)

### Key Finding From the Frozen Baseline
1. **Two completely complementary paradigms — confirmed across Google Gemini 4, Decision 1, Jev, Eevo, and Qwen:**
   - **Step 2 (Forecasting likelihood + 3-field SMS advice on accepted commitments):** Generative models lead decisively—`gemini-4-neon` (**85.1%**), Distil-tuned `Qwen3.5-4B` (**81.6%**), untrained `Qwen3.5-4B` (**79.3%**), and `gemini-3.1-pro-preview` (**74.7%**) all strongly outperform zero-output-token decision models (`gemini-decision-1` 48.3%, `jev` 51.7%, `eevo-sys1` 48.3%, `eevo-cb` 52.9%) *and* generate the human-readable `primary_risks` + `recommended_adjustments` needed for SMS.
   - **Step 1 (Fast gating / catching unaccepted or unclear turns):** Zero-output-token decision models—`jev` (**97.1% recall**, 197ms), `eevo-sys1` (**96.1%**, 258ms), `gemini-decision-1` (**85.3%**, 310ms, `$0.047/1k`), and `eevo-cb` (**85.3%**, 277ms)—decisively beat every zero-shot generative LLM (`Qwen3.5-4B` 39.2%, `gemini-3.1-pro-preview` 41.2%, and even `gemini-4-neon` 41.2% at 8.9s & `$17.27/1k`) because generative LLMs assume an assigned task is already accepted.
2. **Why Pledge's Hybrid + Offline-Capable Architecture Follows Directly From the Data:**
   - Use **`gemini-decision-1` (`310ms`, `$0.047/1k`, 0 output tokens)** + deterministic Rust rules for instant live SMS intent/clarity gating (routing open-world questions to **Tavily + Gemini 4** without touching commitment drafts), while running **Distil-tuned local `Qwen3.5-4B` (`81.6%` in-scope, `$0/1k`, 100% private)** for commitment forecasting over private `TursoDB` history—and degrading cleanly to 100% offline local Qwen (`PLEDGE_OFFLINE=true`) whenever Wi-Fi is off.

---

## 2. Local 1-Layer LoRA vs. Full-Depth Distil Cloud LoRA

Both train `Qwen/Qwen3.5-4B` (`enable_thinking: false`, 2 epochs) on the same synthetic data, with one key capacity difference:

| Aspect | Local MLX LoRA (`model/training/iteration-1/train_local.py`) | Distil Cloud Post-Training (`model/training/iteration-1/train.yaml`) |
|---|---|---|
| **Layers adapted** | Final **1 of 32** layers (`num_layers: 1`, `rank: 16`, `scale: 4.0`, 3.7 MB adapter; layers 0–30 frozen & cached) | **Full-depth LoRA across all 32 layers** |
| **Role in experiment** | Fast, memory-safe Apple Silicon lower bound | Full representational capacity for deeper attention shifts |

---

## 3. Re-running the local adapter evaluation

```bash
# Score your post-trained local Qwen3.5-4B against the locked 189-row baseline
PLEDGE_MODEL_URL=http://127.0.0.1:8080/v1 \
PLEDGE_MODEL_NAME=qwen3.5-4b-commitment \
python3 model/eval/run_benchmark.py --limit 189 --workers 4 \
  --backends local-base-saved,local-ft
```

---

## 4. Data Scaling Reality

| Stage | Dataset Size | Cost (GLM Flash) | What It Solves | What It Still Cannot Solve |
|---|---|---|---|---|
| **Hackathon v1** | **300 synthetic rows** | ~$0.55 on `D5` | Teaches Step 1 acceptance boundary + strict 3-field JSON + obvious risk signals. | Rare edge cases and nuanced counterfactuals. |
| **Iteration 2** | **1,000–2,000 synthetic rows** | ~$2–$4 | Saturates matched counterfactual pairs (accepted vs. unaccepted, fixed vs. flexible deadline, strong vs. late vs. zero history). | Still trained on synthetic judgment, not real-world delivery reality. |
| **Production Loop** | **200–500 real SMS traces** (`pledge export-traces`) | $0 (organic) | Calibrates forecasts to **actual observed on-time delivery rates** for your team/org. | Requires real usage over weeks. |
