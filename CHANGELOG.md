# Changelog

All notable changes to **Pledge** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-11-28

Baseline release for the Macathon hackathon — private, local-model commitment reality-check over SMS.

### Added
- **5-crate Rust 2024 workspace** (`pledge-domain`, `pledge-inference`, `pledge-transport`, `pledge-store`, `pledge-server`) with `#![forbid(unsafe_code)]`, strict semantic newtypes (`PhoneNumber`, `CommitmentId`, `ProposalText`, `RiskList`, `AdjustmentChoice`, `CommitmentWindow`, `HistoryLimit`, `RequestTimeout`, `SamplingTemperature`, `ClarificationRound`), and 35 positive, negative, and `proptest` contract tests.
- **Locked 3-field forecast contract** (`success_likelihood`, `primary_risks` ≤ 3, `recommended_adjustments`; planning judgment `decision` intentionally excluded).
- **Fluid propose-and-steer SMS flow** (`ADR-004`):
  - Forgiving 3-turn clarification (`NEEDS CLARIFICATION`) asking the smallest clarifying question.
  - Numbered `Next step?` adjustment choices (`1`–`3` / `ADJUST`) for `LOW` and `MEDIUM` commitments that apply & re-forecast immediately.
  - Free-text follow-up tweaks in `AwaitingConfirmation` merge onto the pending proposal rather than discarding it; `YES` / `KEEP` consciously locks in the promise as-is.
- **Transport & inference adapters:** Vonage Messages API v1 (`api.nexmo.com/v1/messages`) + local `stdout` simulator behind the `Transport` trait; OpenAI-compatible local inference client (`mlx_lm.server`, `llama-server`, Ollama, vLLM) + offline heuristic mock behind `ModelClient`.
- **Continuous learning loop:** Immutable decision-time commitment ledger (`pledge-store`) and `pledge export-traces` JSONL export pairing promises + predictions with real observed outcomes (`DONE` / `LATE` / `MISSED`).
- **Benchmark & training pipeline (`model/`):** Frozen 189-row `D5` benchmark and 6-baseline evaluation harness (`model/eval/run_benchmark.py`) comparing `jev-1.14.0`, `eevo-1.4` (SystemOne & consequence), untrained local `Qwen/Qwen3.5-4B`, `gemini-3.1-pro-preview`, and heuristic baseline.
- **Obsidian knowledge base (`VAULT/`):** Architecture docs, ADRs (`ADR-001` through `ADR-004`), evaluation notes, and daily operation logs.
