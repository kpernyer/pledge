# Untrained Qwen3.5-4B baseline

Qwen agreed with 109 of 189 reviewed synthetic likelihood labels (57.7%). It forecast a likelihood on 62 of the 102 cases requiring clarification. Of 87 accepted commitments, it matched the reviewed risk band on 69 (79.3%). All 189 responses parsed and passed the structural three-field checks.

| Reference / prediction | Needs clarification | Low | Medium | High |
|---|---:|---:|---:|---:|
| Needs clarification | 40 | 27 | 15 | 20 |
| Low | 0 | 22 | 8 | 0 |
| Medium | 1 | 1 | 21 | 0 |
| High | 0 | 0 | 8 | 26 |

On the 150 pilot inputs, 81 labels matched. On the 39 retained top-up inputs, 28 matched. Always choosing the most common label would match 102/189 (54.0%).

For the unanswered request to Ravi (benchmark row 181), the model asked for confirmation but returned medium. For Tom's nod (row 183), it returned needs clarification. For Marcus's accepted quote with both prices approved (row 188), it returned medium and asked for written confirmation, although the promise and latest time were already explicit.

## Method

The official Qwen/Qwen3.5-4B checkpoint (revision 851bf6e806efd8d0a36b00ddf55e13ccb7b8cd0a) ran on Apple Silicon with MLX-LM 0.32.2 using the original weights, greedy decoding, thinking disabled, and a 384-token response limit. The system and user messages were the only inputs. The frozen dataset hash and per-row outputs are in [predictions.jsonl](predictions.jsonl). [metrics.json](metrics.json) contains the exact counts, and [evaluate.py](evaluate.py) is the runner. No project fine-tuning was performed.

These figures measure agreement with a synthetic reference. The structural check covers JSON formatting, allowed likelihood labels, string-list fields and the risk count. The prose quality of every risk and suggestion has not been separately scored.
