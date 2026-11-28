# Model System (`model/`)

Everything responsible for training, serving, and honestly evaluating Pledge's local **4B commitment-likelihood decision model** (`Qwen3.5-4B`).

- `inference/` — Rust crate `pledge-inference`: `ModelClient` trait, OpenAI-compatible HTTP client (`mlx_lm.server`, `llama-server`, Ollama, vLLM), and `HeuristicMockClient`.
- `training/` — Distil training workspace (`scope.md`, `draft_job_description.json`, `log.md`, `baseline/`, `benchmark/`, `dataset-uploads/`).
- `data/train/` — v1 synthetic training generation configs (`model/training/dry-runs/`).
- `data/test/` — Frozen **189-row `D5` v1** benchmark (`model/training/benchmark/v1/test.jsonl`: 34 `high`, 23 `medium`, 30 `low`, 102 `out_of_scope`).
- `data/train-v2/` — Cleaned **226-row commitment-centric v2** Distil dataset bundle (`model/training/v2/dataset/`: de-identified, 5-feature Commitment Briefs, + `expand-train-600.yaml` for scaling to 800+ rows).
- `data/test-v2/` — Cleaned **184-row commitment-centric v2** benchmark (`model/training/benchmark/v2/test.jsonl`: 48 `high`, 32 `medium`, 43 `low`, 61 commitment-ambiguity `out_of_scope`).
- `eval/` — Honest 6-baseline benchmark runner (`run_benchmark.py`) and locked `D5` leaderboard (`EVALUATION.md`) comparing Heuristic, Untrained/Post-Trained `Qwen3.5-4B`, `gemini-3.1-pro-preview`, `jev-1.14.0`, and `eevo-1.4` (SystemOne & Consequence).
