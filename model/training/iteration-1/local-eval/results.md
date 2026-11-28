# First local Qwen3.5-4B LoRA benchmark

Frozen D5 contains 189 reviewed synthetic proposals. Each model saw the same system prompt and proposal. Both used greedy decoding with thinking disabled and a 384-token response limit.

| Metric | Base Qwen3.5-4B | Final LoRA adapter |
|---|---:|---:|
| Exact likelihood label | 109/189 (57.7%) | 107/189 (56.6%) |
| Correctly flagged cases needing clarification | 40/102 (39.2%) | 39/102 (38.2%) |
| Accepted commitments incorrectly sent for clarification | 1/87 (1.1%) | 1/87 (1.1%) |
| Correct risk band on accepted commitments | 69/87 (79.3%) | 68/87 (78.2%) |
| Low reference forecast as high | 0/30 (0.0%) | 0/30 (0.0%) |
| Valid three-field structure | 189/189 (100.0%) | 183/189 (96.8%) |
| Valid structure including a reason and request when clarification is predicted | 189/189 (100.0%) | 183/189 (96.8%) |
| Exact label on pilot | 81/150 (54.0%) | 77/150 (51.3%) |
| Exact label on top-up | 28/39 (71.8%) | 30/39 (76.9%) |

The adapter corrected 10 previous errors and introduced 12 new ones. The F1 score for recognizing cases needing clarification changed from 55.9% to 54.9%.

## Cases reviewed during benchmark design

| Case | Reviewed label | Base | Trained |
|---|---|---|---|
| 181. Ravi has not replied to a dated quote request | out_of_scope | medium | high |
| 183. Tom nods when asked for Tuesday’s notes | out_of_scope | out_of_scope | out_of_scope |
| 186. Ben aims for Tuesday and promises Friday | medium | medium | medium |
| 188. Marcus accepts Friday with approved prices | high | medium | high |
| 189. Tom accepts and leaves the latest delivery time vague | out_of_scope | out_of_scope | out_of_scope |

On row 181 the adapter labels Ravi high while asking him to confirm. On row 10 it forecasts low for an assigned mobile release and suggests negotiating a later launch despite the immovable date. Both references call for confirming owner acceptance first.

## Model and data

The final checkpoint was chosen before D5 scoring. Its 958,464 trainable parameters are in the last full-attention block. MLX ran on the M2 Max using the official BF16 Qwen3.5-4B checkpoint at revision `851bf6e806efd8d0a36b00ddf55e13ccb7b8cd0a`. Two passes over 300 examples produced 150 Adam updates. On the separate 28-row synthetic validation split, response-token loss fell from 1.4295 to 0.8822 after one pass and 0.8421 after two.

Frozen D5 SHA-256 is `2c7b1fe6df340018cb908e6b6a2f5822292fd3cf341716988b8db102cb294fbc`. Adapter SHA-256 is `df83e602cae494fc45a0e552d41154f7738c388165e2146e54a4941d17352ee3`.

The benchmark measures agreement with reviewed hypothetical judgments. Real delivery outcomes would be needed to establish calibration. The structural checks do not score the quality of every written risk or suggested adjustment. [Per-row answers](predictions.jsonl) · [Confusion matrix](metrics.json) · [Training run](../run.md)
