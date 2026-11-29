# Base `Qwen3.5-4B` 3-Field JSON Baselines on Repaired `test-v2` (`184` Rows)

Both runs evaluate official untrained `Qwen/Qwen3.5-4B` (`temp=0.0`, `enable_thinking=False`, `max_tokens=384`) on the **identical 184 `(user, assistant)` pairs** (`SHA-256` of `(user, assistant)` pairs: `37e6a17a8a3d37624e07cf67d59fcd0256e12c10cbccc7c9c0549837123146c6`), isolating the effect of explicitly requiring `recommended_adjustments` to be a JSON array of strings in every response.

| Metric | `prompt-v1` ([`qwen3.5-4b-prompt-v1/`](../qwen3.5-4b-prompt-v1/metrics.json)) | **Frozen Clarified Prompt** ([`metrics.json`](metrics.json)) |
|---|---:|---:|
| **Dataset SHA-256** | `85554378...` | `f5af33e6...` |
| **Run fingerprint** | `67899d64...` | `5ea78506...` |
| **Usable correct (exact label + valid 3-field JSON)** | `111 / 184` (**60.33%**) | **`135 / 184` (73.37%)** |
| **Raw label agreement (ignoring JSON format)** | `137 / 184` (74.46%) | **`135 / 184` (73.37%)** |
| **Strict 3-field JSON (`list[str]` on both array keys, `<=3` risks)** | `158 / 184` (85.87%) | **`184 / 184` (100.00%)** |
| **In-scope band (`high` / `medium` / `low`)** | `101 / 123` (82.11%) | **`99 / 123` (80.49%)** |
| **Clarification (`out_of_scope`) recall / precision** | `36 / 61` (59.02%) / 100.0% | **`36 / 61` (59.02%) / 100.0%** |
| **Unanchored bare-duration recall** | `0 / 22` (0.00%) | **`0 / 22` (0.00%)** |
| **Well-formed briefs falsely sent for clarification** | `0 / 123` (0.00%) | **`0 / 123` (0.00%)** |
| **Costly false optimism (`low -> high`)** | `0 / 43` (0.00%) | **`0 / 43` (0.00%)** |
| **`recommended_adjustments == []` when `high` predicted** | `48 / 48` (100.0%) | **`47 / 47` (100.0%)** |
| **Fixed/cutoff dates respected (only inputs triggering rigid cues)** | `21 / 29` (72.41%) | **`23 / 29` (79.31%)** |

## Manual Review of Flagged Fixed-Date Rows

- **`prompt-v1` (`8` flagged of `29` applicable -> `21/29` = `72.41%`):** Manually inspected all 8 flagged rows (`rows 18, 41, 62, 99, 105, 119, 125, 131`). All **8 / 8** are true constraint violations recommending deadline extensions or renegotiation against explicitly fixed/immovable dates.
- **Clarified prompt (`6` flagged of `29` applicable -> `23/29` = `79.31%`):** Manually inspected all 6 flagged rows (`rows 10, 35, 49, 69, 77, 134`). All **6 / 6** are true constraint violations (`"Extend the fixed deadline to June 26"`, `"extend the fixed deadline by 2 weeks"`, `"extension or renegotiation of the vendor contract end date"`, `"extend the deadline to 14 weeks"`, `"minor timeline extension"`, `"Extend the deadline to May 15"`).
