---
type: decision
date: 2026-11-29
tags: [sms, inference, evaluation]
ai-first: true
---

# Models and suggestions in SMS iterations

> **For future agents:** The iteration profile combines Jev’s clarification check with local Qwen3.5-4B feasibility forecasts. Review cloud-trained candidates against the frozen baseline before replacing the local forecaster.

Jev and Eevo both caught 22/22 bare durations with the step-by-step prompt. Jev asked for clarification on three well-formed briefs and Eevo on eight. Local base Qwen correctly banded 102/123 well-formed briefs. These observations informed the choice of roles. The live Jev request adds missing-detail and workload questions for the dialogue. The synthetic replay did not evaluate this exact implementation. [[Evaluation & Honest Comparison]]

The operator approved sending the active SMS draft to Jev. Sender metadata, the roster, other threads and ledger history stay local. The local server clock anchors tentative deadlines. A thread stores its offer until the user confirms or edits it (and replying with a pure date override such as `"Thursday"` or `"by Dec 4"` to a `DraftOffer::SelfAndDate` offer preserves self-ownership in one turn while rejecting teammates, hedges, negations, questions, and unanchored durations), and tracking requires a separate confirmation. The local Qwen weights are the unadapted baseline.

[[Pledge]] · [[ADR-008 — Post-Training Path (SFT Distillation + LoRA) Before Deeper Rewiring]] · [[index]] · [[2026-11-29]]
