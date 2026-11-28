# First commitment-model training batch

The teacher writes both alternatives to a shared request. Only the owner's response changes. The packaging task runs separately from the production forecast contract. The training upload uses ordinary individual three-field forecasts and the frozen D5 benchmark.

- Generator: GLM 5.3 Flash. Independent validator: GLM 5.3. Student: Qwen3.5-4B.
- The 8-pair quality check on D0 is e66093bf-1b74-4692-b87d-2f902951a26c, quoted $0.16.

- The first generator produced two valid pairs. Revised the authoring task to request only the paired envelope, used one generation per model call, and used the valid pairs as examples. Second check 92bf5e65-12bf-44fd-b690-6a2d06b345eb, quoted $0.03.

- full-generation quote: Dry run, nothing was started. | Estimated Cost:                         $0.45 | Balance:                                $200.00 | Synthetic Data Tokens:                  173,004 (zai.glm-5.3-flash)

- full-generation: 4dfb5cbd-28f5-4d84-85f9-77e77c5c0c69
- The revised smoke dataset contained 10 pairs (the 2 seeds plus 8 new), and every forecast passed deterministic checks. The blind reviewers agreed on acceptance in 20/20 cases and on the exact likelihood in 16/20. All four disagreements were medium versus low for accepted proposals. For the full run, make timing/capacity more explicit and have the validator recompute feasibility. Review the resulting spread before training.

- memory-dataset: 467ded0d-b375-41cc-b443-7efb65f214b3

- memory-slm quote: Dry run, nothing was started. | Estimated Cost:                         $0.03 | Balance:                                $200.00 | SFT Training Tokens:                    100,708 (medium tier)

- memory-slm: 3542c3dd-fd6c-4e4e-a583-90641ebbd000
- Generated 162 new teacher-authored pairs plus two seed pairs. Selected the first 150 valid unique pairs. None failed the duplicate, benchmark overlap, or JSON checks in prepare.py. The 300 training labels are 150 out_of_scope, 39 high, 51 medium and 60 low. Independently relabeled 15 pairs stratified by accepted risk (30 rows). Acceptance agreed in 30/30, exact labels in 28/30. The two differences (pairs 12 and 97) were high versus medium on achievable tasks with limited history; retained as debatable.
- The memory check uses the 128 longest training rows and 32 longest frozen-test rows, one epoch. The full run uses 300 training rows, 189 frozen evaluation rows and two epochs. Both runs use non-thinking Qwen and a 384-token response limit.
- Diversity check: 145/150 shared scenarios mentioned Priya. The final data preparation varies this synthetic name consistently across each selected pair and its forecast text, excludes names already present in the case, and leaves labels intact. The blind audit and memory check used the pre-substitution wording. Original generated cases remain in full-source.

- After varying names, maximum five-word shingle Jaccard similarity was 0.014 between any shared training scenario and benchmark input and 0.095 between two different shared training scenarios. This detects textual overlap; it does not establish semantic independence.

- train-dataset: f4a5c76f-22d5-454e-81dc-1f3a654eda18

## Local training on the M2 Max

The Distil GPU capacity check repeatedly disconnected during provisioning. With the user's approval, the local run used the same 300 examples uploaded to the full training dataset. The separate 128-example capacity check stayed on Distil.

The first local attempt ran out of GPU memory on its first backward pass with eight trainable blocks and a batch of four. For the retry, the adapter targets the final full-attention block. The first 31 blocks use frozen weights and the MLX inference kernel. Rank 16 gives approximately 958,000 trainable parameters. Training uses one example per microbatch, four microbatches per optimizer update, and 600 microbatches across two passes. The seed is 114 and the learning rate is 0.00005. Only the assistant completion contributes to the loss.

Validation uses the 28 unused synthetic rows. The final adapter is selected in advance for evaluation on all 189 D5 cases, using the baseline runner with greedy decoding, thinking disabled, and a 384-token response limit.

On two retries, macOS interrupted a Metal command to maintain display responsiveness. The local runner now caches the frozen blocks' outputs in 128-token chunks, keeping their attention and recurrent state across chunks. It trains the final block on the full sequence and computes cross-entropy only on assistant tokens. It saves the adapter and optimizer state every five updates. Run from this directory with the same MLX-LM environment as the baseline:

```sh
python train_local.py /path/to/Qwen3.5-4B
python ../baseline/qwen3.5-4b/evaluate.py /path/to/Qwen3.5-4B --adapter local-adapter --output local-eval
```

Completed all 150 local optimizer updates. Final D5 score was 107/189 versus 109/189 for the base. Clarification recall was 39/102, accepted risk-band agreement was 68/87, and 183/189 answers passed the structural checks. The remote capacity job was left untouched and last observed as JOB_RUNNING. [Full benchmark results](local-eval/results.md)

## Overnight Distil capacity check

The Mac login agent `ai.pledge.distil-capacity-watch` checks the 128-row capacity job every two minutes while online. Distil was still reattaching to GPU job 1054 at setup. The monitor waits during active provider retries and submits the same dataset and config again after a terminal failure, checking available credit and reconciling an ambiguous creation response against the remote job list. [Live status and attempt IDs](server-watch/status.json) · [Monitor](server-watch/watch.py). The full 300-row cloud experiment remains deferred pending the recognition-data revision.

## Full cloud run on the original 300 examples

Requested alongside the capacity check, using the original full dataset f4a5c76f-22d5-454e-81dc-1f3a654eda18 for two epochs with frozen D5 for evaluation. The fresh quote is $0.12 for 452,150 training tokens. Available credit before submission was $199.97.

Distil accepted [6d075f5f-c0d2-4d6d-82ae-453af71d2e07](https://app.distillabs.ai/slms/6d075f5f-c0d2-4d6d-82ae-453af71d2e07) at 20:02 UTC. [Full-run monitor](full-server-watch/status.json)

The full cloud retry [61369a9e](https://app.distillabs.ai/slms/61369a9e-d817-4aa2-9f3b-16a9f73f01d6) reached JOB_SUCCESS on November 28. The monitor recorded success at 22:58 CET. Scored all 189 downloaded predictions against frozen D5 by prompt and reference. Exact labels 113/189, local base 109/189, local adapter 107/189. Clarification 42/102, accepted bands 71/87, valid three-field structure 183/189, low forecast high 0/30. [Per-run comparison](evaluation/comparison.json)
