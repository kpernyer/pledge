# Commitment Benchmark v2 (`test-v2`) — Repaired & Audited

- **File:** `model/training/benchmark/v2/test.jsonl` (symlinked at `model/data/test-v2/test.jsonl`)
- **Rows:** `184`
- **SHA-256:** `85554378af0943715fe4e3b7b32b34cb42e98b8bdf503cb05dc8db73545ee42a`
- **Builder & independent auditors:** [`model/training/v2/build_v2_datasets.py`](../../v2/build_v2_datasets.py)
- **Provenance & audit manifest:** [`provenance.json`](provenance.json)

## Class Distribution

| `success_likelihood` | Count | Share | What It Evaluates |
|---|---:|---:|---|
| `high` | 48 | 26.1% | Well-formed commitment brief with realistic slack, ready prerequisites, and strong/manageable track record (`recommended_adjustments: []` enforced as an explicit v2 rule) |
| `medium` | 32 | 17.4% | Well-formed commitment brief with moderate slack, dependency, or zero-history uncertainty |
| `low` | 43 | 23.4% | Well-formed commitment brief with severe execution bottlenecks (blocking prerequisites past deadline, zero slack + shared load, repeated slip/quality-cut history) |
| `out_of_scope` | 61 | 33.2% | **Commitment-level ambiguity only:** missing/non-observable deliverable (`31`) or missing/vague/unanchored timing (`30`, including `24` bare-duration pilot cards) |
| **Total** | **184** | **100%** | **123 in-scope briefs (66.8%) + 61 commitment-ambiguity cases (33.2%)** |

## Provenance & Audit Guarantees
1. **Preserves frozen v1 (`benchmark/v1/test.jsonl`, SHA-256 `2c7b1fe6...`) untouched.** Note that raw `v2` accuracy cannot be compared directly against `v1` (`D5`) accuracy to claim a feature-engineering win because `v2` changes both the task boundary and the features; compare Base `Qwen3.5-4B` and any `v2`-trained adapter on this exact `184`-row `test-v2` split.
2. **Exact accounting of the 59 reclassified pilot rows:** Retains all **24** pilot cases that had genuine timing gaps (unanchored durations without start/end dates) in `out_of_scope`, and restores the **35** pilot planning cards (plus **1** top-up planning card, `D5` row `167` = **36** total) that had clear deliverables, concrete deadlines, and reviewed `high`/`medium`/`low` labels.
3. **Drops the 5 pure conversational speech-act items** (`D5` rows `180–184`, including Ravi's unanswered quote request and Tom's silent nod); those are now enforced at the Rust server boundary (`pledge-domain::AcceptanceEvidence`) and covered by dedicated end-to-end server tests in `server/pledge-server/tests/contracts_and_properties.rs`.
4. **Independent post-build verification (`184/184` pass):**
   - Bounded `Owner:` / `Team:` stripping stops at commas and field headers so every in-scope brief preserves both its visible deliverable and dependable timing ahead of history (fixing earlier truncation on comma-delimited rows `121`, `129`, `131`).
   - `0` `$` signs remaining (`77` `D5` rows had `$` in v1).
   - `0` fixed-deadline adjustment contradictions under independent stem co-occurrence audit.
