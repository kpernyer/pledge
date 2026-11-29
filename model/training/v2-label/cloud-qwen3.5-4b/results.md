# Results — Final Distil Cloud `v2-label` Run (`Qwen3.5-4B`, 226 Rows, 2 Epochs)

- **SLM ID:** `3eaebeec-2d27-485c-8bbc-51898baaa17d` (`JOB_SUCCESS` at `2026-11-29T05:51:06Z` / `06:51` CET)
- **Dashboard:** https://app.distillabs.ai/slms/3eaebeec-2d27-485c-8bbc-51898baaa17d
- **Parent Dataset:** `a9f4ca60-6470-41c7-a4b7-a58a8689ebd0` (`226` train, `184` test)
- **Spend:** `$0.056635` (`$0.06` quoted & debited from hackathon prepaid credit; `$199.80` remaining; `$0.00` personal spend)
- **Artifacts Pulled (`07:17` CET, >6.5h before `14:00` CET cutoff):**
  - Adapter archive: `output/model/model.tar` (`359,823,360` bytes, SHA-256 `8cfd5dd5bbbd74f112259ca45d8519f7a77bf7f0b9a94f95c39c9509d43294aa`, gitignored)
  - Extracted adapter config: [adapter_config.json](output/adapter-metadata/adapter_config.json)
  - Cloud metrics: [distil-metrics.json](output/distil-metrics.json)
  - Saved 184-row predictions: [distil-predictions.jsonl](output/distil-predictions.jsonl)
  - Row-by-row paired audit: [row-comparison.jsonl](output/row-comparison.jsonl) · [evaluation-summary.json](output/evaluation-summary.json)
  - Training & vLLM evaluation log: [job.log](output/job.log)

---

## 1. Verified Actual Layer & Module Coverage

Inspection of [adapter_config.json](output/adapter-metadata/adapter_config.json) and the `256` tensor headers inside `model-adapter/adapter_model.safetensors` (`339,776,632` bytes) establishes the exact parameterization used by Distil Cloud (`distillib.training.trl.sft_trainer`, PEFT `0.22.0`):

| Parameter | Local 4-Block MLX LoRA | Distil Cloud LoRA (`3eaebeec`) |
|---|---|---|
| Base checkpoint | `Qwen/Qwen3.5-4B` (BF16) | `Qwen/Qwen3.5-4B` (BF16) |
| Language blocks adapted | `4 / 32` (`layers.28`–`31`) | **`32 / 32` (`layers.0`–`31`)** (`layers_to_transform: null`, vision tower excluded) |
| Rank (`r`) / `lora_alpha` / dropout | `16` / `32` / `0.0` | **`64` / `64` / `0.0`** |
| `target_modules` | Attention + DeltaNet + MLP projections on top 4 blocks | `["down_proj", "k_proj", "gate_proj", "o_proj", "up_proj", "q_proj", "v_proj"]` |
| Realized module coverage across `Qwen3.5-4B`'s hybrid blocks | Top 3 linear + top 1 full-attention block | `mlp.{gate,up,down}_proj` on **all `32` blocks** (`192` tensors) + `self_attn.{q,k,v,o}_proj` on **all `8` full-attention blocks** (`64` tensors; the `24` Gated DeltaNet blocks use `in_proj_*`/`out_proj` names and are adapted via their MLPs) |
| Saved LoRA tensors & trainable params | `~3.76M` | **`256` FP32 tensors = `84,934,656` (`84.93M`) trainable params (`22.6×` local)** |
| Schedule & convergence | `3` epochs, `lr = 5e-5`, selected by `24`-row `val_loss` (`0.4268`) | `2.0` epochs (`194.4s`, `234,886` tokens), peak `lr = 5e-5` -> `0`, final step `loss ~ 1.3e-5–1.4e-3`, `mean_token_accuracy = 1.0` (no validation early stopping) |

---

## 2. Cloud-Internal Parity Check (Same vLLM `seed=123` Evaluator)

Distil Cloud evaluated both untuned `Qwen/Qwen3.5-4B` and the rank-64 adapter under the identical vLLM `bfloat16` harness ([distil-metrics.json](output/distil-metrics.json), [job.log](output/job.log#L203-L212)):

| Metric (`n = 184`) | Cloud Untuned `Qwen3.5-4B` | Cloud Tuned `Qwen3.5-4B` (`3eaebeec`) | Cloud Delta |
|---|---:|---:|---:|
| **`binary` (exact 4-class match)** | **`0.7228` (`133 / 184`)** | **`0.5815` (`107 / 184`)** | **`-14.13 pp` (`-26` rows)** |
| `rouge` | `0.7228` | `0.5815` | `-14.13 pp` |
| `llm-as-a-judge` (`zai.glm-5.3-low-thinking`) | `0.7228` | `0.5815` | `-14.13 pp` |
| `llm-as-a-judge-reference-free` | `0.7500` | `0.5707` | `-17.93 pp` |

Even before comparing to the local MLX baseline, cloud SFT degraded exact 4-class accuracy by **26 briefs** under Distil's own evaluator.

---

## 3. Benchmark Gate Evaluation vs. Untrained `Qwen3.5-4B` (`138 / 184`)

| Gate Criterion | Target | Untrained Local `Qwen3.5-4B` | Local 4-Block LoRA (`r=16`) | Distil Cloud 32-Block LoRA (`r=64`) | Gate Result |
|---|---:|---:|---:|---:|---|
| **Overall exact label** | **`> 138 / 184`** | `138 / 184` (`75.00%`) | `129 / 184` (`70.11%`) | **`107 / 184` (`58.15%`)** | **MISS** (`-31`, McNemar `p = 0.0017`) |
| **Bare durations caught** | **`> 0 / 22`** | `0 / 22` (`0.0%`) | `0 / 22` (`0.0%`) | **`22 / 22` (`100.0%`)** | **PASS** |
| **Well-formed risk bands** | **`>= 102 / 123`** | `102 / 123` (`82.93%`) | `93 / 123` (`75.61%`) | **`48 / 123` (`39.02%`)** | **MISS** (`-54` bands; `32 / 123` false OOS) |
| **Costly `low -> high`** | **`0 / 43`** | `0 / 43` | `0 / 43` | **`0 / 43`** | **PASS** |
| **Overall Gate Verdict** | All 4 required | Reference incumbent | Missed | **Missed (`2 / 4`)** | **CLOSE SYNTHETIC ROUND** |

### Confusion Matrix (`expected` rows × `predicted` columns, `184/184` valid label strings)

| Reference \ Predicted | `out_of_scope` | `low` | `medium` | `high` | Total |
|---|---:|---:|---:|---:|---:|
| **`out_of_scope`** (`61`) | **59** | 1 | 1 | 0 | 61 |
| **`low`** (`43`) | 17 | **6** | 20 | 0 | 43 |
| **`medium`** (`32`) | 9 | 0 | **17** | 6 | 32 |
| **`high`** (`48`) | 6 | 0 | 17 | **25** | 48 |
| **Predicted Total** | **91** | **7** | **55** | **31** | **184** |

---

## 4. Root-Cause Diagnosis: Why `32`-Block Rank-64 SFT Caught `22 / 22` Bare Durations Yet Lost `54` In-Scope Bands

Comparing the `226` training rows against the `184` test rows explains both shifts without guesswork:

1. **Spurious `Duration:` Lexical Shortcut (`22 / 30` False Clarifications on Valid Dated Projects):**
   - In `v2-label/dataset/train.jsonl` (`226` rows), **`22` `out_of_scope` rows** contain a `Duration:` or `Estimated effort:` header and **`0` in-scope rows** contain that header (`P(out_of_scope | "Duration:" or "Estimated effort:") = 22/22 = 100%` in training, because the positive halves of the matched pairs were phrased `"Due N weeks from today."` without a `Duration:` field).
   - In `benchmark/v2-label/test.jsonl` (`184` rows), **`30` well-formed staffed-project briefs** include **both** a concrete deadline (`Deadline: 12 weeks from now`, `by March 15 (fixed)`, `by August 30`) **and** `Duration: N weeks/months`.
   - Whereas the shallow 4-block rank-16 adapter (`3.76M` params, validation-selected) under-fit that cue (`0 / 22` bare durations, `0 / 30` dated+duration false OOS), the full 32-block rank-64 cloud adapter (`84.93M` params, `train_loss -> 1e-5`) memorized the lexical `Duration:` feature: it caught all **`22 / 22`** bare durations **by also misclassifying `22 / 30` (`73.3%`) valid dated `Duration:` briefs as `out_of_scope`** (plus `10` other false OOS = `32 / 123` needless clarifications).
2. **Amplified `medium` Band Collapse on Remaining In-Scope Briefs:**
   - Across the in-scope briefs not sent to `out_of_scope`, `20 / 43` reference-`low` cases and `17 / 48` reference-`high` cases shifted to `medium` (leaving only `7` total `low` predictions across all `184` briefs). Deeper capacity (`84.93M` vs. `3.76M` params) amplified rather than cured the `40:57:59` synthetic training prior / regression-to-`medium` effect observed locally.

---

## 5. Decision

Per the predeclared gate in [run.md](run.md):
1. **Close this synthetic-training round.** Keep `model/training/v2/expand-train-600.yaml` on hold; do **not** spend further credits scaling synthetic variants before fixing compositional feature balance and collecting real outcomes.
2. **Retain untrained `Qwen3.5-4B` as the local incumbent** (`138 / 184` = `75.00%` label-only; `135 / 184` = `73.37%` usable 3-field JSON with `100%` schema validity under the clarified array prompt), paired with the default-closed server-side `AcceptanceEvidence` gate.
3. **Shift next effort to collecting real commitment outcomes** (recording pre-deadline forecasts against observed scope, date, and quality delivery in `pledge-store`).
