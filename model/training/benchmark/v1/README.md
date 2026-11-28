# Commitment benchmark v1

The frozen test file has 189 synthetic cases. Its SHA-256 digest is `2c7b1fe6df340018cb908e6b6a2f5822292fd3cf341716988b8db102cb294fbc`. The [Distil dataset](https://app.distillabs.ai/datasets/d51f5d00-650a-465c-8894-3f28a858d362) contains the same benchmark.

| Reference | Cases |
|---|---:|
| Needs clarification (`out_of_scope`) | 102 |
| Low | 30 |
| Medium | 23 |
| High | 34 |

Rows 1–150 come from the cleaned pilot. A second review checked all 150 proposals for evidence of acceptance and a delivery time others could rely on. It changed 59 forecast labels to `out_of_scope`. For this review, a reported undertaking such as “the team commits to” counts as acceptance. A proposed owner alone leaves acceptance unclear. A duration alone requires a start point or an agreed delivery event. The [pilot review](pilot-review.json) records affected references using zero-based raw pilot indices.

Rows 151–189 come from the [45-case top-up](../../synthetic-test/top-up-1/new.jsonl). Reviewers labeled every input without seeing its generated answer. The exact likelihood matched on 39 of 45. Five cases with debatable risk bands and one internally contradictory case were held out. Eleven retained references were corrected, including one likelihood label. The [dispositions](../../synthetic-test/top-up-1/review/adjudication.json) use one-based top-up case numbers.

The user approved representative judgments in the [review sample](../../synthetic-test/top-up-1/review/sample.md) and specified that an unexplained nod should prompt confirmation. Reference labels represent reviewed judgments on hypothetical proposals. There are no observed future outcomes in this benchmark.
