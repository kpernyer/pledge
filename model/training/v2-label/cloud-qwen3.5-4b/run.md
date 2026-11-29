# Distil Cloud Run — `v2-label` (`Qwen3.5-4B`, 226 Examples, 2 Epochs)

- **SLM ID:** `3eaebeec-2d27-485c-8bbc-51898baaa17d`
- **Dashboard:** https://app.distillabs.ai/slms/3eaebeec-2d27-485c-8bbc-51898baaa17d
- **Parent Dataset ID:** `a9f4ca60-6470-41c7-a4b7-a58a8689ebd0` ([distil-dataset.json](../distil-dataset.json), https://app.distillabs.ai/datasets/a9f4ca60-6470-41c7-a4b7-a58a8689ebd0)
- **Submitted At:** `2026-11-29T05:16:23.717356Z` (`06:16:23` CET / Berlin time; deadline to pull artifacts `< 14:00` CET)
- **Student Model:** `Qwen3.5-4B` (`enable_thinking: false`)
- **Task Configuration:** `base.task: question-answering`, `synthgen.output_is_json: false`, `tuning.num_train_epochs: 2`, `tuning.max_completion_length: 16` ([input/config.yaml](input/config.yaml))
- **Splits:**
  - Train: `226` rows (`40 high`, `57 medium`, `59 low`, `70 out_of_scope` including `22` matched `"Due N weeks from today."` vs. `"Estimated effort / Duration: N weeks."` pairs), SHA-256 `8feccdf435184751d7d8716e607b0a6d87cdbd4745aa6b4f5eaa29eec139f960`
  - Test: `184` rows (`48 high`, `32 medium`, `43 low`, `61 out_of_scope` including `22` bare-duration pilot cards), SHA-256 `c3f4fc5f0b1891ae9fc7b16bba60762fbe2b13a0375d71d6ad39c75aa55aed27`
- **Billing:**
  - Dry-run quote ([dry-run.json](dry-run.json)): `226,540` `sft_training_tokens` (`medium` pricing group) = **`$0.056635` (`$0.06`)**
  - Prepaid credit balance before submission: `$199.8617855` (`$199.86`)
  - Prepaid credit balance after submission: `$199.8051505` (`$199.80`, zero personal spend)

## Decision Gate (Frozen Pre-Evaluation)

1. **Actual Layer Coverage Verification:** Inspect `output/job.log` and `output/model/model.tar` (`adapter_config.json`) before drawing any conclusion about LoRA depth, because [input/config.yaml](input/config.yaml) leaves layer coverage unspecified.
2. **Cloud-Internal Parity Check:** Compare Distil's untuned (`base_model_performance.binary`) vs. tuned (`tuned_model_performance.binary`) `Qwen3.5-4B` scores under the identical cloud evaluation (`distil slm metrics --output json 3eaebeec-2d27-485c-8bbc-51898baaa17d`).
3. **Benchmark Criteria vs. Untrained `Qwen3.5-4B` (`138 / 184` = `75.00%`):**
   - Overall exact label accuracy **`> 138 / 184`** (beating the local 4-block adapter's `129 / 184` alone does not clear the gate).
   - Unanchored bare-duration recall **`> 0 / 22`** (`0 / 22` on untrained Qwen).
   - Well-formed in-scope risk-band accuracy **`>= 102 / 123`**.
   - Costly false optimism (`low -> high`) **`0 / 43`** (or explicitly flagged if `> 0`).
4. **Action Rule:**
   - **Pass:** Test the recipe on fresh commitment briefs.
   - **Miss:** Close this synthetic-training round (`expand-train-600.yaml` stays on hold) and shift effort to collecting real commitment outcomes.
