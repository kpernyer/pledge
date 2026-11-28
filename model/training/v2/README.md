# Commitment Dataset v2 (`train-v2`) — Cleaned & Feature-Reduced

This directory holds the **second training and validation data source** focused strictly on **the commitment itself** rather than who owns or verbally accepted it (leaving v1 untouched while the v1 Distil Cloud run completes).

## Files

- [`scope-v2.md`](scope-v2.md) — Narrowed task definition and reduced 5-feature **Commitment Brief** schema.
- [`build_v2_datasets.py`](build_v2_datasets.py) — Deterministic, zero-leakage builder transforming existing Distil-generated v1 datasets into `train-v2`, `valid-v2`, and `test-v2`.
- [`provenance.json`](provenance.json) — SHA-256 digests, class counts, repair counts, and 5-gram Jaccard leakage checks (`max train/valid vs. test = 0.0526`).
- [`dataset/`](dataset/) (symlinked at `model/data/train-v2`) — Complete 4-file Distil Dataset upload bundle:
  - `config.yaml` — `Qwen3.5-4B` student (`enable_thinking: false`, 2 epochs, `max_completion_length: 384`)
  - `job_description.json` — v2 commitment-centric `task_description`, generation instructions, and judge rubric
  - `train.jsonl` — **226 cleaned training rows** (`40 high`, `57 medium`, `59 low`, `70 out_of_scope` across `156` unique teacher scenarios; `32` `high` rows normalized to `[]` adjustments and `18` immovable-deadline violations repaired)
  - `test.jsonl` — **184 cleaned benchmark rows** (identical to `model/training/benchmark/v2/test.jsonl`)
- [`valid.jsonl`](valid.jsonl) — **24 scenario-disjoint validation rows** (`5 high`, `5 medium`, `6 low`, `8 out_of_scope` from `16` held-out teacher scenarios) for local MLX checkpoint validation.
- [`expand-train-600.yaml`](expand-train-600.yaml) — Ready-to-run Distil synthetic expansion config (`zai.glm-5.3-flash-low-thinking`, 4 orthogonal commitment-only mutators) to top up `train-v2` from `226` rows to **~826 rows** for ~$0.75–$1.10.

## Quick Commands

### 1. Benchmark Any Model on `test-v2`
```bash
python3 model/eval/run_benchmark.py \
  --dataset model/data/test-v2/test.jsonl \
  --limit 184 \
  --backends heuristic,local-base,gemini
```

### 2. Upload v2 Bundle to Distil Cloud & Price Optional 600-Row Expansion
```bash
# Upload cleaned v2 dataset (226 train + 184 test)
distil dataset create --name commitment-likelihood-v2 --data model/training/v2/dataset

# Always dry-run price first before generating or training:
distil dataset generate-train <V2_DATASET_ID> --config model/training/v2/expand-train-600.yaml --dry-run
distil slm train <V2_DATASET_ID> --config model/training/v2/dataset/config.yaml --dry-run
```
