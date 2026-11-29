# Commitment Dataset v2 (`train-v2`) — Repaired, Audited & Acceptance-Gated

This directory holds the **repaired commitment-centric v2 dataset suite** (`v2.1`) focused strictly on **conditional feasibility of the commitment brief itself**, paired with server-side acceptance gating (`pledge-domain::AcceptanceEvidence`) in `pledge-server`.

> **Hold on synthetic expansion:** Keep `expand-train-600.yaml` on hold. Base `Qwen3.5-4B` has now been scored once on `test-v2` (`137/184` = `74.5%` exact label, `101/123` = `82.1%` in-scope, `36/61` = `59.0%` OOS recall with `0/22` on bare durations, `158/184` strict schema due to `25` string-vs-list `out_of_scope` questions, and `92/100` fixed-date compliance — see [`baseline/qwen3.5-4b/results.md`](baseline/qwen3.5-4b/results.md)). Train on the repaired `226`-row `v2` split first before generating additional synthetic rows.

## Files

- [`scope-v2.md`](scope-v2.md) — Narrowed conditional-feasibility task definition, 5-signal **Commitment Brief** schema, and explicit v2 normalization rules (`recommended_adjustments: []` on `high`; `0` `$` amounts).
- [`build_v2_datasets.py`](build_v2_datasets.py) — Deterministic builder + three independent post-build auditors (`audit_promise_preserved`, `independent_fixed_date_audit`, `audit_no_wording_shortcut`).
- [`evaluate_v2.py`](evaluate_v2.py) — Greedy (`temp=0`, `enable_thinking=False`, `max_tokens=384`) local MLX evaluator for Base `Qwen3.5-4B` and `v2` LoRA adapters on `test-v2`.
- [`provenance.json`](provenance.json) — SHA-256 digests, class counts, repair counts (`32` `high` rows normalized to `[]`, `33` fixed-date adjustments repaired), and audit pass results (`0` `$` signs, `0` fixed-date contradictions, `0/8` top-13 train OOS trigram recall on `valid-v2`).
- [`dataset/`](dataset/) (symlinked at `model/data/train-v2`) — Valid Distil Dataset upload directory:
  - `config.yaml` — `Qwen3.5-4B` student (`enable_thinking: false`, 2 epochs, `max_completion_length: 384`)
  - `job_description.json` — v2 `task_description`, generation instructions, and judge rubric
  - `train.jsonl` — **226 cleaned training rows** (`40 high`, `57 medium`, `59 low`, `70 out_of_scope` across `156` unique teacher scenarios; SHA-256 `f7b8dcf3...`)
  - `test.jsonl` — **184 repaired benchmark rows** (`48 high`, `32 medium`, `43 low`, `61 out_of_scope`; SHA-256 `85554378...`)
- [`valid.jsonl`](valid.jsonl) — **24 validation rows** (`5 high`, `5 medium`, `6 low` from `16` held-out teacher scenarios + **8 independently authored ambiguities** covering omitted deadlines, concrete dates with vague deliverables, bare durations, and open-ended wishes; SHA-256 `ce97f8e2...`).
- [`expand-train-600.yaml`](expand-train-600.yaml) — Deferred Distil synthetic expansion config (hold until after initial v2 baseline + 226-row evaluation).

## Commands

### 1. Score Local Base `Qwen3.5-4B` (or a `v2` Adapter) on `test-v2`
```bash
/private/tmp/macathon-qwen-baseline/bin/python model/training/v2/evaluate_v2.py \
  /private/tmp/macathon-model-Qwen3.5-4B \
  --output model/training/v2/baseline/qwen3.5-4b
```

### 2. Upload `v2` Dataset & Price Jobs on Distil CLI
```bash
# 1) Validate & upload the 226-train / 184-test bundle (no --name flag):
distil dataset create --data model/training/v2/dataset --output json
# -> record the returned <V2_BASE_DATASET_ID>

# 2) Dry-run price 2-epoch Qwen3.5-4B training on the 226-row v2 bundle first:
distil slm create-from-dataset --dry-run \
  --config model/training/v2/dataset/config.yaml \
  <V2_BASE_DATASET_ID>

# 3) (Deferred — only if expansion is needed later) Dry-run synthetic expansion:
distil dataset generate-synthetic-data-train --dry-run \
  --config model/training/v2/expand-train-600.yaml \
  <V2_BASE_DATASET_ID>
# Note: generate-synthetic-data-train creates a NEW child Dataset ID.
# Pass that NEW <V2_EXPANDED_DATASET_ID> (not <V2_BASE_DATASET_ID>) to:
#   distil slm create-from-dataset --config model/training/v2/dataset/config.yaml <V2_EXPANDED_DATASET_ID>
```
