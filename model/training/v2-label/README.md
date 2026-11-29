# Label-Only Jev-Like Decision Dataset (`v2-label`)

Fixed-split label-only derivative of repaired `v2` (`226` train, `24` valid, `184` test), where the assistant target is strictly one of `out_of_scope`, `low`, `medium`, or `high` (`base.task: question-answering`, `synthgen.output_is_json: false`, `tuning.max_completion_length: 16`).

- **Results & Jev comparison:** [`results.md`](results.md)
- **Dataset builder:** [`build_v2_label.py`](build_v2_label.py)
- **Label evaluator (manifest-guarded):** [`evaluate_label.py`](evaluate_label.py)
- **Live Jev (`jev-1.14.0`) runner:** [`run_jev_v2.py`](run_jev_v2.py) → [`baseline/jev/metrics.json`](baseline/jev/metrics.json)
- **Local MLX LoRA trainer:** [`train_local_label.py`](train_local_label.py)
- **Validated Distil Dataset ID:** `a9f4ca60-6470-41c7-a4b7-a58a8689ebd0` ([`distil-dataset.json`](distil-dataset.json))

## Distil Cloud Training Quotes (Dry-Run Priced at $0.03–$0.06)

```bash
# Always dry-run first; omit --dry-run only when ready to submit:
distil slm create-from-dataset --dry-run --config model/training/v2-label/dataset/config.yaml \
  a9f4ca60-6470-41c7-a4b7-a58a8689ebd0

# Smaller / alternate student candidates on the exact same Dataset:
distil slm create-from-dataset --dry-run --config model/training/v2-label/student-qwen3.5-0.8b.yaml \
  a9f4ca60-6470-41c7-a4b7-a58a8689ebd0
distil slm create-from-dataset --dry-run --config model/training/v2-label/student-lfm2.5-1.2b.yaml \
  a9f4ca60-6470-41c7-a4b7-a58a8689ebd0
```
