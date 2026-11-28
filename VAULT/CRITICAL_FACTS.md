---
type: critical-facts
date: 2026-11-28
tags:
  - meta
ai-first: true
---

# Critical Facts

- **Project:** Pledge — private, local-model commitment reality-check over SMS (Macathon hackathon project).
- **Stack:** Rust 2024 Cargo workspace (`pledge-domain`, `pledge-inference`, `pledge-transport`, `pledge-store`, `pledge-server`), Axum 0.8, `proptest`.
- **Model:** Distilled `Qwen3.5-4B` (`model/training/scope.md`) served locally via OpenAI-compatible `/v1/chat/completions` (`mlx_lm.server`, `llama-server`, Ollama, vLLM).
- **Messaging:** Vonage Messages API v1 (SMS) behind transport-agnostic `Transport` trait.
- **Schema Lock:** Exact 3-field JSON (`success_likelihood`, `primary_risks` <= 3, `recommended_adjustments`). No `decision` field.
- **Code Standards:** Root `AGENTS.md` — no stringly-typed semantics, no anonymous intervals, no untyped semantic numbers, mandatory negative + property tests.
