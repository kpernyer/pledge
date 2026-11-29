# Pledge v2 comparison on 184 commitment briefs

All nine configurations saw the same briefs and reference labels. The 123 well-formed briefs have 48 high, 32 medium and 43 low references. The other 61 require clarification, including 22 with an effort estimate and no dependable deadline. Exact agreement measures how closely a model follows this synthetic rubric. Forecast calibration requires observed delivery outcomes.

| Model and configuration | Correct in required format / 184 | Correct label / 184 | Correct band / 123 | Clarifications caught / 61 | Bare durations caught / 22 | Needless clarifications / 123 |
|---|---:|---:|---:|---:|---:|---:|
| Base Qwen3.5-4B, original JSON prompt | 111 | 137 | 101 | 36 | 0 | 0 |
| Base Qwen3.5-4B, clarified JSON array instruction | 135 | 135 | 99 | 36 | 0 | 0 |
| Base Qwen3.5-4B, label only (local MLX) | 138 | 138 | 102 | 36 | 0 | 0 |
| Four-block Qwen LoRA, label only (`r=16`, local MLX) | 129 | 129 | 93 | 36 | 0 | 1 |
| **Distil Cloud 32-block Qwen LoRA, label only (`r=64`, `3eaebeec`)** | **107** | **107** | **48** | **59** | **22** | **32** |
| Jev 1.14.0, step-by-step choice prompt | 153 | 153 | 92 | 61 | 22 | 3 |
| Eevo SystemOne 1.4, step-by-step choice prompt | 150 | 150 | 89 | 61 | 22 | 8 |
| Jev 1.14.0, verbatim Qwen definitions | 132 | 132 | 93 | 39 | 2 | 0 |
| Eevo SystemOne 1.4, verbatim Qwen definitions | 133 | 133 | 96 | 37 | 0 | 0 |

All nine recorded zero low-to-high errors on the 43 reference-low cases. A correct label in valid JSON checks the response structure. The suitability of the advice needs a separate review. The four-choice API arms and label-only Qwen arms provide no advice. [JSON scoring and fixed-date review](../v2/baseline/qwen3.5-4b/results.md) · [Paired scoring protocol](comparison-protocol.md) · [Distil Cloud 32-block run report](cloud-qwen3.5-4b/results.md) · [Step-by-step Eevo predictions](baseline/eevo-systemone/predictions.jsonl) · [Matched API and Qwen results](comparison-results.json)

### Confusion Matrices on `v2-label` (`expected` rows × `predicted` columns)

- **Untrained `Qwen3.5-4B` (`138 / 184` = `75.0%`):**
  - `out_of_scope` (`61`): `36 out_of_scope`, `12 low`, `3 medium`, `10 high` (`0/22` bare durations caught)
  - `low` (`43`): `38 low`, `5 medium`
  - `medium` (`32`): `7 low`, `19 medium`, `6 high`
  - `high` (`48`): `3 medium`, `45 high`
- **Local Top-4-Block LoRA `Qwen3.5-4B` (`129 / 184` = `70.1%`, best valid checkpoint `val_loss=0.4268` down from `0.6082`):**
  - `out_of_scope` (`61`): `36 out_of_scope`, `12 low`, `4 medium`, `9 high` (`0/22` bare durations caught)
  - `low` (`43`): `34 low`, `9 medium`
  - `medium` (`32`): `1 out_of_scope`, `4 low`, `25 medium`, `2 high`
  - `high` (`48`): `14 medium`, `34 high`
- **Actual `Jev` (`jev-1.14.0`, `153 / 184` = `83.2%`, `1,835 ms` median, `~$0.464 / 1k`):**
  - `out_of_scope` (`61`): **`61 out_of_scope`** (**`22/22` bare durations caught!**)
  - `low` (`43`): `1 out_of_scope`, `41 low`, `1 medium`
  - `medium` (`32`): `17 low`, `15 medium`
  - `high` (`48`): `2 out_of_scope`, `1 low`, `9 medium`, `36 high`
- **Distil Cloud 32-Block Rank-64 LoRA `Qwen3.5-4B` (`3eaebeec-2d27-485c-8bbc-51898baaa17d`, `107 / 184` = `58.2%`, cloud untuned `133 / 184` = `72.3%`):**
  - `out_of_scope` (`61`): **`59 out_of_scope`** (**`22/22` bare durations caught**), `1 low`, `1 medium`
  - `low` (`43`): `17 out_of_scope`, `6 low`, `20 medium`
  - `medium` (`32`): `9 out_of_scope`, `17 medium`, `6 high`
  - `high` (`48`): `6 out_of_scope`, `17 medium`, `25 high`

---

## Interpretation

- **Prompt repair.** Requiring an array in every JSON response raised schema compliance from 158 to 184 and usable answers from 111 to 135. Raw label agreement moved from 137 to 135. Label-only Qwen reached 138. Although the aggregate scores are close, the clarified JSON and label-only runs chose different labels on 26 of the 184 briefs. These prompt variants also differ in instructions and output budget, so they cannot isolate the effect of explaining a forecast.
- **Advice about fixed dates.** The original prompt passed the automated check on 21/29 applicable responses and the clarified prompt on 23/29. The denominator includes schema-valid medium or low predictions whose inputs trigger a rigid-date cue. The manual review corroborated the eight and six flags respectively. The six remaining cases matter for a user acting on the advice.
- **Local training.** With the same Qwen prompt, decoder and 184 inputs, the 226-row adapter gained six cases and lost fifteen. It moved eleven correct high answers and four correct low answers to medium. Both Qwen models missed all 22 bare durations and correctly banded 26/30 well-formed briefs containing a `Duration:` field. Adapter depth, training mix and wording are possible explanations. Identifying a cause requires varying one at a time. [Paired changes by row](comparison-results.json)
- **Provider presentation.** The earlier four-way API prompts put the two-step procedure in the question. The matched runs distribute Qwen’s instructions and verbatim definitions across native API fields. Jev and Eevo caught all 22 bare durations with the first presentation and two and zero respectively with the second. Each configuration ran once. Report the wording with the model.
- **Exploratory two-stage replay.** For each saved row, return clarification when the step-by-step Jev answer requests it, otherwise use base label-only Qwen’s original answer. This gives 160/184 (61/61 clarifications, 99/123 correct bands). Using the verbatim-definition Jev answers in the same replay gives 141/184. The routing idea was examined after seeing test scores. Freeze it and test it on fresh briefs before considering it for deployment.

## Distil cloud run & candidates

Completed the `$0.06` (`$0.0566` debited) `Qwen3.5-4B` 2-epoch Distil Cloud run (`3eaebeec-2d27-485c-8bbc-51898baaa17d` on dataset `a9f4ca60-6470-41c7-a4b7-a58a8689ebd0`). Inspecting `adapter_config.json` and the `256` tensor headers inside `model.tar` verified that Distil adapted **all `32 / 32` language-model blocks at rank `r = 64`, `lora_alpha = 64` (`84.93M` trainable parameters)** — `22.6×` larger than the local 4-block rank-16 adapter. Under Distil's own vLLM evaluator, accuracy fell from `133 / 184` (`72.28%` untuned) to `107 / 184` (`58.15%` tuned). Because `22 / 22` training examples containing `Duration:` or `Estimated effort:` were `out_of_scope` (`0` in-scope training rows carried a `Duration:` header), full-depth SFT memorized that lexical cue: it caught `22 / 22` bare durations on test, **at the cost of misclassifying `22 / 30` well-formed dated test briefs containing `Duration:` as `out_of_scope`** (`32 / 123` total needless clarifications) and collapsing remaining `low`/`high` predictions into `medium` (`48 / 123` correct bands). Per the predeclared gate, this synthetic-training round is closed with untrained `Qwen3.5-4B` retained as incumbent. [Full cloud run audit](cloud-qwen3.5-4b/results.md) · [Dataset receipt](distil-dataset.json)

| Student Candidate | Config File | 2-Epoch SFT Tokens | Distil Price / Outcome |
|---|---|---:|---:|
| **`Qwen3.5-4B`** | [`dataset/config.yaml`](dataset/config.yaml) | `226,540` (medium tier) | **$0.06 debited — completed (`107 / 184`, gate missed)** |
| **`Qwen3.5-0.8B`** (smaller same-family) | [`student-qwen3.5-0.8b.yaml`](student-qwen3.5-0.8b.yaml) | `226,540` (small tier) | $0.03 quote (held) |
| **`LFM2.5-1.2B-Instruct`** (alt family) | [`student-lfm2.5-1.2b.yaml`](student-lfm2.5-1.2b.yaml) | `215,076` (small tier) | $0.06 quote (held) |
