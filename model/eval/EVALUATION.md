# Model Evaluation & Lessons Learned

> *"The pilot uses synthetic judgments. To test predictive value later, compare forecasts with observed outcomes on later commitments, including a baseline such as the on-time, accepted delivery rate for similar past work."* — [`model/training/scope.md`](../training/scope.md)

Pledge maintains two SHA-256-frozen synthetic benchmarks testing distinct architectural formulations, while collecting sequence-preserving real outcomes in `TursoDB` (`GET /api/v1/learning-dataset`) for empirical calibration.

---

## 1. Frozen `D5` Benchmark (`189` Rows — End-to-End 2-Step Task)

`model/data/test/test.jsonl` (`SHA-256: 2c7b1fe6...` — `34 high`, `23 medium`, `30 low`, `102 out_of_scope`) tests a single model call asked to perform **both** Step 1 (verify explicit owner acceptance, observable deliverable, and dependable deadline) and Step 2 (score likelihood and return 3-field SMS advice).

| Configuration | 4-Class Acc | In-Scope Acc (`87`) | Clarity / OOS Recall & F1 (`102`) | Costly (`low -> high`) | Valid 3-Field JSON | Median / P95 ms | Est. $/1k | Execution |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| **`B0`: Heuristic rules** | 33.3% | 41.4% | 26.5% / 41.5% | 0 / 30 | 100% | 0 / 0 ms | $0.000 | Local |
| **`B1`: `Qwen/Qwen3.5-4B` (untrained)** | 57.7% | 79.3% | 39.2% / 55.9% | 0 / 30 | **100%** | local | $0.000 | Local |
| **`S1`: `Qwen3.5-4B` (local 1-block MLX LoRA)** | 56.6% | 78.2% | 38.2% / 54.9% | 0 / 30 | 96.8% | local | $0.000 | Local |
| **`S2`: `Qwen3.5-4B` (Distil Cloud 32-block LoRA, `61369a9e`)** | **59.8%** | **81.6%** | 41.2% / 57.9% | 0 / 30 | 96.8% | local-ready | $0.000 | Local-ready |
| **`B2a`: `gemini-3.1-pro-preview`** | 56.6% | 74.7% | 41.2% / 57.9% | 0 / 30 | **100%** | 8,116 / 11,207 ms | $3.168 | Cloud |
| **`B2b`: `gemini-4-neon`** | **61.4%** | **85.1%** | 41.2% / 58.3% | 0 / 30 | **100%** | 8,934 / 25,118 ms | $17.274 | Cloud |
| **`B2c`: `gemini-decision-1` (0 output tokens)** | 68.3% | 48.3% | **85.3% / 78.7%** | 0 / 30 | Prob only | **310 / 568 ms** | **$0.047** | Cloud |
| **`B3`: `jev-1.14.0` (0 output tokens)** | **76.2%** | 51.7% | **97.1% / 85.0%** | 0 / 30 | Prob only | **197 / 223 ms** | $0.373 | Cloud |
| **`B4a`: `eevo-1.4` SystemOne (0 output tokens)** | 74.1% | 48.3% | **96.1% / 84.8%** | 0 / 30 | Prob only | 258 / 561 ms | **$0.024** | Cloud |
| **`B4b`: `eevo-1.4` Consequence (0 output tokens)** | 70.4% | 52.9% | 85.3% / 82.1% | 0 / 30 | Prob only | 277 / 413 ms | **$0.041** | Cloud |

**What `D5` established:**
- Zero-output-token decision models (`jev-1.14.0`, `eevo-1.4`, `gemini-decision-1`) catch `85–97%` of ambiguous or unaccepted inputs in `~200–310ms`, whereas every zero-shot generative LLM—including `gemini-4-neon`—plateaus around `39–41%` OOS recall because generative models treat bare task assignments as accepted commitments.
- Conversely, on accepted in-scope commitments (`87` rows), generative models (`74.7–85.1%`) outperform every zero-output-token decision model (`48.3–52.9%`) and generate the grounded risks and adjustments needed for an SMS reply.

---

## 2. Frozen `v2` & `v2-label` Benchmarks (`184` Rows — Conditional Feasibility)

After moving verbal owner-acceptance gating to deterministic Rust (`AcceptanceEvidence::evaluate`), `model/data/test-v2/test.jsonl` (`SHA-256: 85554378...` — `48 high`, `32 medium`, `43 low`, `61 out_of_scope` missing deliverable or dependable date, including `22` unanchored duration estimates) isolates conditional commitment feasibility across `226` training, `24` validation, and `184` test briefs.

### 2.1 Full 3-Field JSON Task (`test-v2`)

| Configuration | Raw Label / 184 | Valid JSON + Correct Label / 184 | Schema-Valid JSON / 184 | Fixed-Date Pass (`29` applicable) |
|---|---:|---:|---:|---:|
| **Base `Qwen3.5-4B` (original v2 prompt)** | 137 (`74.5%`) | 111 (`60.3%`) | 158 (`85.9%`) | 21 / 29 (`72.4%`) |
| **Base `Qwen3.5-4B` (clarified array-of-strings prompt)** | 135 (`73.4%`) | **135 (`73.4%`)** | **184 (`100.0%`)** | 23 / 29 (`79.3%`; **29 / 29** after Rust guardrail) |

### 2.2 Isolated 4-Class Label Task (`test-v2-label`)

| Configuration | Correct / 184 | In-Scope Band / 123 | Clarifications / 61 | Bare Durations / 22 | False Clarifications / 123 |
|---|---:|---:|---:|---:|---:|
| **Base `Qwen3.5-4B` (local MLX)** | **138 (`75.0%`)** | **102 (`82.9%`)** | 36 | 0 | **0** |
| **Local 4-Block MLX LoRA (`r=16`, `3.76M` params)** | 129 (`70.1%`) | 93 (`75.6%`) | 36 | 0 | 1 |
| **Distil Cloud 32-Block LoRA (`r=64`, `84.93M` params, `3eaebeec`)** | 107 (`58.2%`)* | 48 (`39.0%`) | **59** | **22** | 32 (`22/30` dated `Duration:`) |
| **`jev-1.14.0` (step-by-step native criteria)** | **153 (`83.2%`)** | 94 (`76.4%`) | **59** | **22** | 3 |
| **`jev-1.14.0` (verbatim Qwen label criteria)** | 132 (`71.7%`) | 93 (`75.6%`) | 39 | 2 | 0 |
| **`eevo-1.4` SystemOne (step-by-step native criteria)** | 150 (`81.5%`) | 91 (`74.0%`) | **59** | **22** | 8 |
| **`eevo-1.4` SystemOne (verbatim Qwen label criteria)** | 133 (`72.3%`) | 96 (`78.0%`) | 37 | 0 | 0 |

*\*Under Distil Cloud's vLLM evaluator, untuned `Qwen3.5-4B` scored `133/184` (`72.3%`) vs. `107/184` (`58.2%`) tuned (`0/43` `low -> high` errors across all runs).*

---

## 3. Technical Takeaways

1. **Hold synthetic SFT when training features contain unbalanced shortcuts:** In `train-v2` (`226` rows), all `22` examples with a `Duration:` or `Estimated effort:` header were `out_of_scope` (`0` in-scope). Full-depth LoRA (`32/32` blocks, `r=64`) memorized `"Duration:" -> out_of_scope`, catching `22/22` bare durations while misclassifying `22/30` valid dated commitments containing `Duration:`. Keeping LoRA removable allowed retaining unadapted `Qwen3.5-4B` in production while closing the synthetic expansion round.
2. **Decision APIs are highly sensitive to field decomposition:** Presenting the exact same `v2` rules as a two-question decomposition vs. verbatim 4-way label text moved `Jev` from `153/184` (`22/22` bare durations) to `132/184` (`2/22`) and `Eevo` from `150/184` to `133/184`. Prompt structure is part of the evaluated system.
3. **Real calibration requires sequence-preserving, pre-deadline records:** Synthetic teacher labels measure rubric agreement, not real-world delivery probability. `TursoStore` (`ADR-011`) records immutable promises before deadlines alongside pre-commit steering (`SupersededBeforeCommit`) and post-commit `EXTEND` revisions (`SupersededByRenegotiation`) so future calibration reflects actual delivery outcomes.

## Re-Running Benchmarks

```bash
# Frozen 189-row D5 benchmark (run_manifest fingerprinted)
PLEDGE_MODEL_URL=http://127.0.0.1:8080/v1 \
PLEDGE_MODEL_NAME=qwen3.5-4b-commitment \
python3 model/eval/run_benchmark.py --limit 189 --workers 4 --backends local-base-saved,local-ft
```
