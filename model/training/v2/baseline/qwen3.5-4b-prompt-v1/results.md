# Base `Qwen3.5-4B` Baseline on Repaired `test-v2` (`184` Rows)

- **Model:** Official `Qwen/Qwen3.5-4B` (`851bf6e806efd8d0a36b00ddf55e13ccb7b8cd0a`), no fine-tuning, greedy decoding (`temp=0`), `enable_thinking=False`, `max_tokens=384`.
- **Benchmark:** [`model/training/benchmark/v2/test.jsonl`](../../../benchmark/v2/test.jsonl) (`184` rows: `48 high`, `32 medium`, `43 low`, `61 out_of_scope`)
- **Dataset SHA-256:** `85554378af0943715fe4e3b7b32b34cb42e98b8bdf503cb05dc8db73545ee42a`
- **Artifacts:** [`metrics.json`](metrics.json) · [`predictions.jsonl`](predictions.jsonl)

> **Scope note:** Raw `v2` accuracy cannot be compared directly with `v1` (`D5` `109/189`) to claim a feature-engineering gain, because `v2` narrows the task to conditional commitment feasibility (with speaker acceptance enforced by `pledge-domain::AcceptanceEvidence` in the server) as well as reducing features. Compare `v2`-trained models against this exact `184`-row Base `Qwen3.5-4B` baseline.

---

## Summary Metrics

| Metric | Base `Qwen3.5-4B` on `test-v2` |
|---|---:|
| **Exact 4-class label** | **137 / 184 (74.46%)** |
| **In-scope risk band (`high` / `medium` / `low`)** | **101 / 123 (82.11%)** |
| **Clarification (`out_of_scope`) recall / precision / F1** | **36 / 61 (59.02%) / 100.0% / 74.23%** |
| **Well-formed briefs falsely sent for clarification** | **0 / 123 (0.0%)** |
| **Costly false optimism (`low -> high`)** | **0 / 43 (0.0%)** |
| **Strict 3-field JSON (`list[str]` on both array keys, `<=3` risks)** | **158 / 184 (85.87%)** |
| **`recommended_adjustments == []` when `high` predicted** | **48 / 48 (100.0%)** |
| **Fixed/cutoff dates respected on `medium`/`low` predictions** | **92 / 100 (92.0%)** |

### Confusion Matrix (`expected` rows × `predicted` columns)

| Expected \ Predicted | `out_of_scope` | `low` | `medium` | `high` | Total |
|---|---:|---:|---:|---:|---:|
| **`out_of_scope`** | **36** | 12 | 5 | 8 | 61 |
| **`low`** | 0 | **36** | 7 | 0 | 43 |
| **`medium`** | 0 | 5 | **26** | 1 | 32 |
| **`high`** | 0 | 0 | 9 | **39** | 48 |

---

## What the Baseline Reveals Before Spending Training Credits

1. **Repaired rows `121`, `129`, and `131` are cleanly grounded:**
   - All three previously truncated comma-delimited rows now retain their deliverable and deadline, and Base `Qwen3.5-4B` predicts `medium`, `medium`, and `low` respectively while citing the restored rate-limiter, 4-week payments test suite, and 6-week contractual notification cutoff.
2. **One dominant `out_of_scope` blind spot (`0/22` on bare durations):**
   - Vague/non-observable deliverables: **30 / 30 (100.0%)** caught.
   - Vague or omitted deadlines: **6 / 9 (66.7%)** caught.
   - **Bare durations without a start or target delivery date (`"Duration: 12 weeks"`): 0 / 22 (0.0%) caught** (`22` of all `25` missed `out_of_scope` cases!). Base Qwen treats an unanchored duration as if a deadline had been set.
3. **Why 26 rows failed `schema_valid` (`158 / 184`):**
   - `25` of the `26` failures are `out_of_scope` predictions where Base Qwen emitted `"recommended_adjustments": "<question>"` as a **bare string** instead of a 1-element JSON array `["<question>"]` (because the v2 prompt bullet wrote `or 1 concise clarifying question` rather than explicitly repeating `list of strings`). `1` row (`row 125`) hit a `primary_risks` repetition loop (`149` items).
4. **Fixed-deadline discipline (`92 / 100`):**
   - `8` of `100` valid `medium`/`low` predictions still suggested extending or moving a rigid deadline.

These three concrete gaps—(a) bare unanchored durations (`0/22`), (b) array-typed `recommended_adjustments` on `out_of_scope` (`11/36`), and (c) the `8` residual fixed-date slips—give the `226`-row `train-v2` run a crisp, measurable target without needing a 600-row expansion first.
