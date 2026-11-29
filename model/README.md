# Model Subsystem (`model/`)

Inference adapters, frozen benchmarks, and post-training experiments for Pledge's local **`Qwen3.5-4B`** commitment forecaster and supporting decision/grounding models.

## Layout

- **`inference/` (`pledge-inference` Rust crate):**
  - `ModelClient` trait & `OpenAiCompatClient` (`mlx_lm.server`, `llama-server`, Ollama, vLLM) enforcing `SamplingTemperature::DETERMINISTIC` (`0.0`), `<think>` block stripping, and locked 3-field `Forecast` parsing.
  - `SmsComposer` & `FallbackChainComposer` (conversational SMS phrasing with deterministic fallback).
  - `JevClient` (`jev.rs`) — opt-in draft clarity and `WorkSize` reader (`POST https://api.typesafe.ai/v1/systemone`).
  - `GeminiDecisionClient` (`gemini_decision.rs`) — zero-output-token SMS intent router (`models/gemini-decision-1`) separating open-world questions from commitment drafts.
  - `LiveWorldKnowledgeClient` & `TavilyClient` (`world.rs`) — side-effect-free web retrieval and `<320`-char SMS synthesis with local Qwen fallback and zero `TursoDB` history access.
  - `HeuristicMockClient` (`mock.rs`) — zero-network deterministic mock for CI and property tests.
- **`eval/`:**
  - [`EVALUATION.md`](eval/EVALUATION.md) — Complete benchmark results across both frozen suites (`189`-row `D5` and `184`-row `v2` / `v2-label`) and lessons learned.
  - `run_benchmark.py` — Multi-backend benchmark runner with run-manifest fingerprinting.
- **`training/` & `data/`:**
  - [`training/scope.md`](training/scope.md) & [`training/v2/scope-v2.md`](training/v2/scope-v2.md) — Locked v1 and commitment-centric v2 task contracts.
  - `data/test/` (`training/benchmark/v1/test.jsonl`, SHA-256 `2c7b1fe6...`) — Frozen **189-row `D5`** benchmark (`34 high`, `23 medium`, `30 low`, `102 out_of_scope`).
  - `data/train-v2/` & `data/test-v2/` (`training/v2/`, test SHA-256 `85554378...`) — De-identified **5-feature commitment-centric v2** suite (`226` train, `24` scenario-disjoint valid, `184` test: `48 high`, `32 medium`, `43 low`, `61 out_of_scope`).
  - `data/train-v2-label/` & `data/test-v2-label/` (`training/v2-label/`) — Fixed-split 4-way label-only derivative (`out_of_scope | low | medium | high`) used to isolate classification accuracy across local MLX LoRA, Distil Cloud full-depth LoRA, `Jev`, and `Eevo`.
