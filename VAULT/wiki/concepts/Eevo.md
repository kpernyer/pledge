---
type: concept
date: 2026-11-28
tags:
  - model
  - benchmark
  - consequence-model
  - eevo
ai-first: true
---

# Eevo

> **For future agents:** Reference consequence & SystemOne decision model (`eevo-1`, currently resolving to `eevo-1.4` at `https://eevo.io/api/v1/systemone`, auth `Bearer $EEVO_API_KEY`). Returns calibrated `choice` and `score` probability distributions with `output_tokens: 0`, plus multi-stakeholder consequence decisions (`cb-decision` / `cb-decision-direct`). Used as baseline `B4` in Pledge's honest evaluation matrix.

## Verified API Contracts (as of 2026-11-28)
- **Auth:** `Authorization: Bearer $EEVO_API_KEY`
- **Model:** `"eevo-1"` (resolved to `"eevo-1.4"` in live call)
- **Endpoints:**
  1. **SystemOne Decision (Direct):** `POST https://eevo.io/api/v1/systemone` — verified live! Supports `type: "choice"` (with `criteria` map -> returns `choice`, `confidence`, `probabilities`), `type: "score"` (with `criteria` list -> returns `score`, `confidence`, `legend`, `probabilities`), and `type: "noul"`. Uses `output_tokens: 0` and returns a trace ID (`dec_...`).
  2. **Consequence-Based Decision:** `POST https://eevo.io/api/v1/cb-decision` — weighs explicit `options` + `consequences` (`valence: "benefit" | "harm"`) across `stakeholders` and computes expected value.
  3. **Consequence-Based Decision (Direct):** `POST https://eevo.io/api/v1/cb-decision-direct` (`"mode": "direct"`) — **verified live (2026-11-28)!** Takes `context`, `options` (`id`, `description`), and `stakeholders` (`id`, `description`, `values`). Returns per-stakeholder `best`, `confidence`, `probabilities`, `agreement.all_same`, `output_tokens: 0`, and `cost_usd` (~`$0.000017`/call = ~`$0.017` per 1,000 decisions).

## Role in Pledge Evaluation (`B4a` / `B4b`)
- **SystemOne (`B4a`, `type: "choice"`):** Locked 189-row `D5` baseline: **74.1%** 4-class acc (48.3% in-scope, **96.1% OOS recall / 84.8% F1**, 258ms median, ~$0.024/1k, `0` output tokens).
- **Consequence-Based (`B4b`, `cb-decision-direct`):** Locked 189-row `D5` baseline: **70.4%** 4-class acc (52.9% in-scope, **85.3% OOS recall / 82.1% F1**, 277ms median, ~$0.041/1k, `0` output tokens).

## Related
- [[Jev]]
- [[Evaluation & Honest Comparison]]
- [[Pledge]]
