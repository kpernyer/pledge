---
type: concept
date: 2026-11-28
tags:
  - model
  - benchmark
  - decision-model
  - typesafe-ai
ai-first: true
---

# Jev

> **For future agents:** Reference decision model (`jev-latest`, currently `jev-1.14.0`) served by TypeSafe AI (`https://api.typesafe.ai/v1/systemone`), returning calibrated `noul` probability scores over structured state + questions. Used as baseline `B3` in Pledge's honest evaluation matrix.

## Verified API Contract (as of 2026-11-28)
- **Endpoint:** `POST https://api.typesafe.ai/v1/systemone`
- **Auth:** `Authorization: Bearer $TYPESAFE_API_KEY`
- **Model:** `"jev-latest"` (resolved to `"jev-1.14.0"` in live call)
- **Request shape:** `{ "model": "jev-latest", "state": { ... }, "questions": { "<key>": { "type": "noul", "instructions": "..." } } }`
- **Response shape:** `{ "model": "jev-1.14.0", "answers": { "<key>": { "type": "noul", "noul": 0.76 } }, "usage": { "input_tokens": ..., "output_tokens": ... } }`

## Role in Pledge Evaluation (`B3`)
- Compare Jev's calibrated probability (`noul`) on `is_clear_commitment` + `will_succeed_as_written` against Pledge's local `Qwen3.5-4B` 3-field forecast on the frozen 189-row `D5` benchmark (`model/data/test/test.jsonl`). Locked baseline: **76.2%** 4-class acc (51.7% in-scope, **97.1% OOS recall / 85.0% F1**, 197ms median, ~$0.373/1k).

## Related
- [[Eevo]]
- [[Evaluation & Honest Comparison]]
- [[Pledge]]
